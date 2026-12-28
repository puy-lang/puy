//! The lookups of a scope by `openat2` of Linux 5.6 (`docs/design/directory-scope.md` 7.1): the
//! kernel goes through a name of any length in one call and refuses to leave the directory.

use std::ffi::{CStr, CString};
use std::io;
use std::os::fd::{AsFd, AsRawFd, BorrowedFd, FromRawFd, OwnedFd};
use std::sync::OnceLock;

use puy_host::{HostError, HostErrorKind, ScopeLinks};

use super::{
    Dir, Found, Last, PASS, RETRIES, Result, Scope, Walk, c_name, link_target, os_error, parts,
};

/// `struct open_how` of the kernel.
#[repr(C)]
struct OpenHow {
    flags: u64,
    mode: u64,
    resolve: u64,
}

// `linux/openat2.h`
const RESOLVE_NO_XDEV: u64 = 0x01;
const RESOLVE_NO_MAGICLINKS: u64 = 0x02;
const RESOLVE_NO_SYMLINKS: u64 = 0x04;
const RESOLVE_BENEATH: u64 = 0x08;

/// `openat2` under `dir`. A signal ends the wait for a FIFO, which starts again.
fn open_beneath(
    dir: BorrowedFd<'_>,
    name: &CStr,
    flags: libc::c_int,
    mode: libc::mode_t,
    links: ScopeLinks,
) -> io::Result<OwnedFd> {
    let mut resolve = RESOLVE_BENEATH | RESOLVE_NO_MAGICLINKS;
    if links == ScopeLinks::NoLinks {
        resolve |= RESOLVE_NO_SYMLINKS;
    }
    open_with(dir, name, flags, mode, resolve)
}

/// `openat2` of the directory `name`, one part, itself: `EXDEV` where another file system is
/// mounted on it, a part of the same one too. `None` without the call.
pub(super) fn open_on_the_same_mount(
    dir: BorrowedFd<'_>,
    name: &CStr,
) -> Option<io::Result<OwnedFd>> {
    let resolve = RESOLVE_NO_XDEV | RESOLVE_NO_SYMLINKS | RESOLVE_NO_MAGICLINKS;
    let flags = libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW;
    is_available(dir).then(|| open_with(dir, name, flags, 0, resolve))
}

/// `openat2` with the flags `resolve`, and its waiting as of [`open_beneath`].
fn open_with(
    dir: BorrowedFd<'_>,
    name: &CStr,
    flags: libc::c_int,
    mode: libc::mode_t,
    resolve: u64,
) -> io::Result<OwnedFd> {
    let creates = flags & libc::O_CREAT != 0;
    let how = OpenHow {
        flags: (flags | libc::O_CLOEXEC) as u64,
        // Refused unless something is created
        mode: if creates { u64::from(mode) } else { 0 },
        resolve,
    };
    loop {
        // SAFETY: the descriptor is open, the name a C string, and `how` has the size given.
        let fd = unsafe {
            libc::syscall(
                libc::SYS_openat2,
                dir.as_raw_fd(),
                name.as_ptr(),
                &raw const how,
                size_of::<OpenHow>(),
            )
        };
        if fd >= 0 {
            let fd = libc::c_int::try_from(fd).expect("a descriptor");
            // SAFETY: a new descriptor that nothing else owns.
            return Ok(unsafe { OwnedFd::from_raw_fd(fd) });
        }
        let error = io::Error::last_os_error();
        if error.kind() != io::ErrorKind::Interrupted {
            return Err(error);
        }
    }
}

/// Whether the kernel has the call and nothing (a container's filter) keeps the process from it.
/// Asked of a name that every kernel with the call accepts, and remembered once that has told; any
/// other failure (no right to go through `dir`, no descriptor left) is only about this time.
fn is_available(dir: BorrowedFd<'_>) -> bool {
    static AVAILABLE: OnceLock<bool> = OnceLock::new();
    if let Some(known) = AVAILABLE.get() {
        return *known;
    }
    let name = c".".to_owned();
    let available = match open_beneath(dir, &name, PASS, 0, ScopeLinks::InsideOnly) {
        Ok(_) => true,
        Err(e) => match e.raw_os_error() {
            Some(libc::ENOSYS | libc::EPERM | libc::EOPNOTSUPP | libc::EINVAL) => false,
            _ => return false,
        },
    };
    *AVAILABLE.get_or_init(|| available)
}

impl Scope {
    /// Opens `path` under the directory, or `None` where only a walk can: when `..` in it kept meeting a rename elsewhere. `name` is the one given, for the errors.
    fn call_beneath(
        &self,
        path: &CString,
        flags: libc::c_int,
        mode: libc::mode_t,
        name: &str,
    ) -> Option<Result<OwnedFd>> {
        for _ in 0..RETRIES {
            match open_beneath(self.dir.as_fd(), path, flags, mode, self.links) {
                Ok(fd) => return Some(Ok(fd)),
                Err(e) if e.raw_os_error() == Some(libc::EAGAIN) => {}
                Err(e) => return Some(Err(self.refused(&e, name))),
            }
        }
        None
    }

    /// The error of a call of `openat2` for `name`.
    fn refused(&self, e: &io::Error, name: &str) -> HostError {
        let no_links = self.links == ScopeLinks::NoLinks;
        match e.raw_os_error() {
            Some(libc::EXDEV) => {}
            Some(libc::ELOOP) if no_links => {}
            _ => return os_error(e),
        }
        // Only for the part at fault: the kernel has refused already, whatever is there now
        match Walk::new(self, name).go(Last::Follow) {
            Err(e) if e.kind == HostErrorKind::PathEscapes => e,
            _ if no_links => HostError::new(HostErrorKind::PathEscapes, "a link is on the way"),
            _ => HostError::new(
                HostErrorKind::PathEscapes,
                "the name leads out of the directory",
            ),
        }
    }

    /// Opens the file `name`, or `None` for the caller to find it first and then open it.
    pub(super) fn open_beneath(
        &self,
        name: &str,
        flags: libc::c_int,
        mode: libc::mode_t,
    ) -> Option<Result<OwnedFd>> {
        if !is_available(self.dir.as_fd()) {
            return None;
        }
        // Without the separators at the end, which mean nothing here
        let path = match c_name(name.trim_end_matches('/')) {
            Ok(path) => path,
            Err(e) => return Some(Err(e)),
        };
        match self.call_beneath(&path, flags, mode, name)? {
            // To the kernel, a separator at the end of a link's target asks for a directory
            Err(e) if matches!(e.os_code, Some(libc::ENOTDIR | libc::EISDIR)) => None,
            opened => Some(opened),
        }
    }

    /// [`Scope::find`] with the kernel's lookup, or `None` where a walk has to.
    pub(super) fn find_beneath(&self, name: &str, last: Last) -> Option<Result<Found<'_>>> {
        if !is_available(self.dir.as_fd()) {
            return None;
        }
        self.look_beneath(name, last).transpose()
    }

    fn look_beneath(&self, name: &str, last: Last) -> Result<Option<Found<'_>>> {
        let mut path: Vec<&[u8]> = parts(name.as_bytes()).collect();
        let entry = match path.last() {
            None | Some(&(b"." | b"..")) => c".".to_owned(),
            Some(part) => {
                let entry = c_name(*part)?;
                path.pop();
                entry
            }
        };
        let dir = if path.is_empty() {
            Dir::Scope(self.dir.as_fd())
        } else {
            match self.call_beneath(&c_name(path.join(&b'/'))?, PASS, 0, name) {
                Some(dir) => Dir::Below(dir?),
                None => return Ok(None),
            }
        };
        let found = Found {
            dir,
            last: entry,
            follow: false,
        };
        if last != Last::Follow {
            return Ok(Some(found));
        }
        match link_target(found.fd(), &found.last) {
            // A walk goes on from there: it counts the links of the whole name
            Ok(_) => Ok(None),
            // Not a link, or nothing: the operation finds out
            Err(e) if matches!(e.raw_os_error(), Some(libc::EINVAL | libc::ENOENT)) => {
                Ok(Some(found))
            }
            Err(e) => Err(os_error(&e)),
        }
    }
}
