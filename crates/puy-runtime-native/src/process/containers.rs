//! What a container is made of besides its namespaces (`Puy.Containers`;
//! `docs/design/linux-containers.md` 5): mounts, the root, the host name and devices. All of it
//! counts for the whole process, whichever thread asks.

use std::ffi::{CStr, CString, OsStr, c_int, c_long, c_ulong};
use std::fs::File;
use std::io;
use std::os::fd::{AsRawFd, OwnedFd, RawFd};
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::Path;
use std::ptr;

use puy_host::{ContainerChange, HostError, MountTarget, OwnedOsHandle};

use super::confined::{check, detached_mount};

pub(crate) fn change_container(change: ContainerChange<'_>) -> Result<(), HostError> {
    match change {
        ContainerChange::Mount {
            kind,
            source,
            target,
            options,
            flags,
        } => mount(
            Some(&text(source)?),
            &match target {
                MountTarget::Path(path) => text(path)?,
                MountTarget::Open(handle) => descriptor_path(descriptor(handle))?,
            },
            Some(&text(kind)?),
            flags.into(),
            Some(&text(options)?),
        ),
        ContainerChange::Bind {
            source,
            target,
            flags,
            recursive,
        } => {
            let source = text(source)?;
            return match target {
                MountTarget::Path(path) => bind(&source, &text(path)?, flags, recursive),
                MountTarget::Open(handle) => {
                    bind_on_open(&source, descriptor(handle), flags, recursive)
                }
            };
        }
        ContainerChange::Unmount {
            parent,
            target,
            detach,
        } => {
            let mut target = text(target)?;
            let mut flags = if detach { libc::MNT_DETACH } else { 0 };
            let mut lookup = 0;
            if let Some(parent) = parent {
                let mut path = descriptor_path(descriptor(parent))?.into_bytes();
                path.push(b'/');
                path.extend_from_slice(target.as_bytes());
                target = CString::new(path).expect("neither part has a NUL");
                flags |= libc::UMOUNT_NOFOLLOW;
                lookup = libc::AT_SYMLINK_NOFOLLOW;
            }
            return unmount(&target, flags)
                .map_err(|error| mount_point_error(&error, &target, lookup));
        }
        ContainerChange::MakePrivate { target } => {
            let target = text(target)?;
            let flags = libc::MS_REC | libc::MS_PRIVATE;
            return mount(None, &target, None, flags, None)
                .map_err(|error| mount_point_error(&error, &target, 0));
        }
        ContainerChange::SwitchRoot { root } => {
            let root = text(root)?;
            let old_root =
                switch_root(&root).map_err(|error| mount_point_error(&error, &root, 0))?;
            leave_root(&old_root)
        }
        ContainerChange::SetHostName { name } => {
            // SAFETY: the name has the length given.
            check(unsafe { libc::sethostname(name.as_ptr().cast(), name.len()) }).map(drop)
        }
        ContainerChange::MakeDevice {
            path,
            block,
            major,
            minor,
            permissions,
        } => {
            let kind = if block { libc::S_IFBLK } else { libc::S_IFCHR };
            make_device(
                path,
                kind,
                libc::makedev(major, minor),
                permissions as libc::mode_t,
            )
        }
    }
    .map_err(|error| HostError::from_io(&error))
}

/// The mount namespace of this process, as the kernel names it.
pub(crate) fn mount_namespace() -> Option<String> {
    let link = std::fs::read_link("/proc/self/ns/mnt").ok()?;
    link.into_os_string().into_string().ok()
}

fn text(text: &str) -> Result<CString, HostError> {
    CString::new(text).map_err(|error| HostError::from_io(&error.into()))
}

fn descriptor(handle: &OwnedOsHandle) -> &OwnedFd {
    let OwnedOsHandle::Fd(fd) = handle;
    fd
}

/// A path to what `fd` holds, for the calls that take no descriptor. No other program can make it
/// name something else: only the `/proc` of the kernel will do, as an image may have a directory
/// of that name with links of its own.
fn descriptor_path(fd: &OwnedFd) -> Result<CString, HostError> {
    // SAFETY: zeros are a valid `statfs`, and the path is a C string.
    let is_proc = unsafe {
        let mut stat: libc::statfs = std::mem::zeroed();
        check(libc::statfs(c"/proc/self/fd".as_ptr(), &raw mut stat)).is_ok()
            // The types of the two differ between C libraries
            && stat.f_type as u64 == libc::PROC_SUPER_MAGIC as u64
    };
    if !is_proc {
        return Err(HostError::unsupported(
            "without /proc, this needs the target as a path",
        ));
    }
    text(&format!("/proc/self/fd/{}", fd.as_raw_fd()))
}

fn mount(
    source: Option<&CStr>,
    target: &CStr,
    kind: Option<&CStr>,
    flags: c_ulong,
    options: Option<&CStr>,
) -> io::Result<()> {
    let pointer = |text: Option<&CStr>| text.map_or(ptr::null(), CStr::as_ptr);
    // SAFETY: each pointer is null or a C string that lives through the call.
    check(unsafe {
        libc::mount(
            pointer(source),
            target.as_ptr(),
            pointer(kind),
            flags,
            pointer(options).cast(),
        )
    })
    .map(drop)
}

fn unmount(target: &CStr, flags: c_int) -> io::Result<()> {
    // SAFETY: `target` is a C string.
    check(unsafe { libc::umount2(target.as_ptr(), flags) }).map(drop)
}

fn bind(source: &CStr, target: &CStr, flags: u32, recursive: bool) -> Result<(), HostError> {
    let below = if recursive { libc::MS_REC } else { 0 };
    let bound = if flags == 0 {
        mount(Some(source), target, None, libc::MS_BIND | below, None)
    } else {
        // The bits are those of the attributes, too
        match bind_with(source, target, flags.into(), recursive) {
            Err(error) if error.raw_os_error() == Some(libc::ENOSYS) => {
                if recursive {
                    return Err(HostError::unsupported(
                        "flags for the mounts below need Linux 5.12 or later",
                    ));
                }
                bind_then_add(source, target, flags.into())
            }
            bound => bound,
        }
    };
    bound.map_err(|error| HostError::from_io(&error))
}

/// [`bind`] on what `target` holds.
fn bind_on_open(
    source: &CStr,
    target: &OwnedFd,
    flags: u32,
    recursive: bool,
) -> Result<(), HostError> {
    const MOVE_MOUNT_T_EMPTY_PATH: c_int = 0x40;
    let bound = detached_mount(source, flags.into(), recursive).and_then(|mounts| {
        move_mount(&mounts, target.as_raw_fd(), c"", MOVE_MOUNT_T_EMPTY_PATH).map_err(|error| {
            // Of a file on a directory, or the reverse, mount(2) says so
            if error.raw_os_error() == Some(libc::EINVAL)
                && is_directory(&mounts)
                    .zip(is_directory(target))
                    .is_some_and(|(source, target)| source != target)
            {
                return io::Error::from_raw_os_error(libc::ENOTDIR);
            }
            error
        })
    });
    match bound {
        Err(error) if error.raw_os_error() == Some(libc::ENOSYS) => {
            // Adding them afterwards takes a path to the new mount, which may have changed by then
            if flags != 0 {
                return Err(HostError::unsupported(
                    "flags for a mount in an open directory need Linux 5.12 or later",
                ));
            }
            bind(source, &descriptor_path(target)?, 0, recursive)
        }
        bound => bound.map_err(|error| HostError::from_io(&error)),
    }
}

fn is_directory(fd: &OwnedFd) -> Option<bool> {
    // SAFETY: zeros are a valid `stat`, and the descriptor is open.
    let mode = unsafe {
        let mut stat: libc::stat = std::mem::zeroed();
        check(libc::fstat(fd.as_raw_fd(), &raw mut stat)).ok()?;
        stat.st_mode
    };
    Some(mode & libc::S_IFMT == libc::S_IFDIR)
}

/// Binds `source`, with the attributes `set` more from the start.
fn bind_with(source: &CStr, target: &CStr, set: u64, recursive: bool) -> io::Result<()> {
    // Links are followed, as by mount(2)
    const MOVE_MOUNT_T_SYMLINKS: c_int = 0x10;
    let mounts = detached_mount(source, set, recursive)?;
    move_mount(&mounts, libc::AT_FDCWD, target, MOVE_MOUNT_T_SYMLINKS)
}

/// Puts the copy `mounts` of [`detached_mount`] on `target`, relative to the directory `base`.
fn move_mount(mounts: &OwnedFd, base: RawFd, target: &CStr, flags: c_int) -> io::Result<()> {
    // The same number on every architecture
    const SYS_MOVE_MOUNT: c_long = 429;
    const MOVE_MOUNT_F_EMPTY_PATH: c_int = 0x4;
    // SAFETY: the paths are C strings, and the descriptors are open.
    check(unsafe {
        libc::syscall(
            SYS_MOVE_MOUNT,
            mounts.as_raw_fd(),
            c"".as_ptr(),
            base,
            target.as_ptr(),
            MOVE_MOUNT_F_EMPTY_PATH | flags,
        )
    })
    .map(drop)
}

/// [`bind_with`] for the kernels before 5.12, whose mount(2) ignores the flags of a new bind.
fn bind_then_add(source: &CStr, target: &CStr, flags: c_ulong) -> io::Result<()> {
    // `.` would go on naming what the mount hides, and so would `/`
    let target = std::fs::canonicalize(OsStr::from_bytes(target.to_bytes()))?;
    if target == Path::new("/") {
        return Err(io::Error::from_raw_os_error(libc::EBUSY));
    }
    let target = CString::new(target.into_os_string().into_vec())?;
    mount(Some(source), &target, None, libc::MS_BIND, None)?;
    add_flags(&target, flags).inspect_err(|_| {
        let _ = unmount(&target, libc::MNT_DETACH);
    })
}

/// Gives the mount on `target` the flags `add` more. The kernel takes all of them anew: leaving
/// one out would clear it, which a user namespace may not do.
fn add_flags(target: &CStr, add: c_ulong) -> io::Result<()> {
    const ST_RELATIME: c_ulong = 0x1000;
    // The flags of statvfs, and those of mount
    const KEPT: [(c_ulong, c_ulong); 8] = [
        (libc::ST_RDONLY, libc::MS_RDONLY),
        (libc::ST_NOSUID, libc::MS_NOSUID),
        (libc::ST_NODEV, libc::MS_NODEV),
        (libc::ST_NOEXEC, libc::MS_NOEXEC),
        (libc::ST_NOATIME, libc::MS_NOATIME),
        (libc::ST_NODIRATIME, libc::MS_NODIRATIME),
        // ST_RELATIME, and ST_NOSYMFOLLOW with MS_NOSYMFOLLOW: not all C libraries have them
        (ST_RELATIME, libc::MS_RELATIME),
        (0x2000, 0x100),
    ];
    // SAFETY: zeros are a valid `statvfs`, and `target` is a C string.
    let now = unsafe {
        let mut stat: libc::statvfs = std::mem::zeroed();
        check(libc::statvfs(target.as_ptr(), &raw mut stat))?;
        stat.f_flag
    };
    let kept = KEPT
        .iter()
        .filter(|(of_stat, _)| now & of_stat != 0)
        .fold(0, |flags, (_, of_mount)| flags | of_mount);
    // Without either, the kernel would choose relatime
    let strict = if now & (libc::ST_NOATIME | ST_RELATIME) == 0 {
        libc::MS_STRICTATIME
    } else {
        0
    };
    let flags = libc::MS_BIND | libc::MS_REMOUNT | kept | strict | add;
    mount(None, target, None, flags, None)
}

/// Makes `root` the root and returns the old one, which now lies on top of it. After a failure
/// nothing has changed.
fn switch_root(root: &CStr) -> io::Result<File> {
    let directory = |path| {
        File::options()
            .read(true)
            .custom_flags(libc::O_PATH | libc::O_DIRECTORY)
            .open(path)
    };
    let before = directory(".");
    let old_root = directory("/")?;
    // SAFETY: the paths are C strings, and the descriptor is open.
    unsafe {
        check(libc::chdir(root.as_ptr()))?;
        // With both the same, no directory of the new root is needed for the old one
        let switched = check(libc::syscall(
            libc::SYS_pivot_root,
            c".".as_ptr(),
            c".".as_ptr(),
        ));
        if let Err(error) = switched {
            if let Ok(before) = before {
                libc::fchdir(before.as_raw_fd());
            }
            return Err(error);
        }
    }
    Ok(old_root)
}

/// Detaches the old root of [`switch_root`]. The new one stays, whatever fails here.
fn leave_root(old_root: &File) -> io::Result<()> {
    // SAFETY: the descriptor is open.
    check(unsafe { libc::fchdir(old_root.as_raw_fd()) })?;
    // A mount below that is shared with another namespace must not go away there, too
    let flags = libc::MS_REC | libc::MS_SLAVE;
    mount(None, c".", None, flags, None)?;
    unmount(c".", libc::MNT_DETACH)?;
    // SAFETY: the path is a C string.
    check(unsafe { libc::chdir(c"/".as_ptr()) }).map(drop)
}

/// The kernel says only "invalid argument" about a `target` that is not where a mount is, or, for
/// a new root on the mount of the old one, "busy". `lookup` are the flags of [`is_mount_point`].
fn mount_point_error(error: &io::Error, target: &CStr, lookup: c_int) -> HostError {
    let code = error.raw_os_error();
    if matches!(code, Some(libc::EINVAL | libc::EBUSY))
        && is_mount_point(target, lookup) == Some(false)
    {
        return HostError::other("not a mount point").with_os_code(code);
    }
    HostError::from_io(error)
}

/// `None` where the kernel does not tell (before 5.8). `lookup` may be `AT_SYMLINK_NOFOLLOW`.
fn is_mount_point(path: &CStr, lookup: c_int) -> Option<bool> {
    const MOUNT_ROOT: u64 = libc::STATX_ATTR_MOUNT_ROOT as u64;
    // SAFETY: zeros are a valid `statx`, and `path` is a C string.
    let stat = unsafe {
        let mut stat: libc::statx = std::mem::zeroed();
        check(libc::syscall(
            libc::SYS_statx,
            libc::AT_FDCWD,
            path.as_ptr(),
            lookup,
            0,
            &raw mut stat,
        ))
        .ok()?;
        stat
    };
    (stat.stx_attributes_mask & MOUNT_ROOT != 0).then_some(stat.stx_attributes & MOUNT_ROOT != 0)
}

/// Until the last step the file has fewer permissions than asked for, never more.
fn make_device(
    path: &str,
    kind: libc::mode_t,
    device: libc::dev_t,
    permissions: libc::mode_t,
) -> io::Result<()> {
    let name = CString::new(path)?;
    // SAFETY: `name` is a C string.
    check(unsafe { libc::mknod(name.as_ptr(), kind | permissions, device) })?;
    let given = give_permissions(path, &name, permissions);
    if given.is_err() {
        let _ = std::fs::remove_file(path);
    }
    given
}

/// Undoes what the umask took.
fn give_permissions(path: &str, name: &CStr, permissions: libc::mode_t) -> io::Result<()> {
    if std::fs::symlink_metadata(path)?.mode() & 0o7777 == permissions {
        return Ok(());
    }
    let change = |flags| {
        // SAFETY: `name` is a C string.
        check(unsafe { libc::fchmodat(libc::AT_FDCWD, name.as_ptr(), permissions, flags) })
            .map(drop)
    };
    change(libc::AT_SYMLINK_NOFOLLOW).or_else(|error| match error.raw_os_error() {
        // Before Linux 6.6 this takes /proc, which a new root may not have yet
        Some(libc::EOPNOTSUPP | libc::ENOSYS | libc::ENOENT) => change(0),
        _ => Err(error),
    })
}
