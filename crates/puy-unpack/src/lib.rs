//! What an executable of `puy build` holds packed, made into files the system can run and load:
//! the runtime of a compressed executable, which `puy-stub` starts (`docs/spec/build.md` 7), and
//! the shared libraries of prebuilt extensions, which the runtime loads (6.11). On Linux they go
//! into memory ([`memory_file`]); elsewhere, and where the memory cannot be used, into the
//! [`cache`]. Also how an executable is started in place of this one on Windows (`child`).

pub mod cache;
#[cfg(windows)]
pub mod child;
#[cfg(any(windows, test))]
mod command_line;
pub mod executable;

/// What a file is once it is unpacked: its length and its SHA-256.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Content {
    pub len: u64,
    pub sha256: [u8; 32],
}

impl Content {
    /// The content of `bytes`.
    pub fn of(bytes: &[u8]) -> Content {
        Content {
            len: bytes.len() as u64,
            sha256: sha256(bytes),
        }
    }

    /// `packed` (Zstandard) unpacked, or `None` when it does not unpack to this content.
    pub fn unpack(&self, packed: &[u8]) -> Option<Vec<u8>> {
        let bytes = shiguredo_zstd::decoder::decode(packed).ok()?;
        (Content::of(&bytes) == *self).then_some(bytes)
    }
}

fn sha256(bytes: &[u8]) -> [u8; 32] {
    ring::digest::digest(&ring::digest::SHA256, bytes)
        .as_ref()
        .try_into()
        .expect("SHA-256 has 32 bytes")
}

/// A new file in memory (`memfd_create(2)`), closed on `exec`. One to run with `fexecve` is
/// `executable`; a library or a runtime that a loader maps does not need it, and then the file
/// also works where the system lets no file in memory run (`vm.memfd_noexec`).
#[cfg(target_os = "linux")]
pub fn memory_file(name: &std::ffi::CStr, executable: bool) -> std::io::Result<std::fs::File> {
    create_memory_file(name, executable, 0)
}

/// A copy of `file` in memory to run with `fexecve`, which nothing can change any more
/// (`F_SEAL_WRITE`).
#[cfg(target_os = "linux")]
pub fn sealed_copy(name: &std::ffi::CStr, file: &std::fs::File) -> std::io::Result<std::fs::File> {
    use std::os::fd::AsRawFd;
    let mut memory = create_memory_file(name, true, libc::MFD_ALLOW_SEALING)?;
    copy_range(file, 0, file.metadata()?.len(), &mut memory)?;
    let seals = libc::F_SEAL_SHRINK | libc::F_SEAL_GROW | libc::F_SEAL_WRITE | libc::F_SEAL_SEAL;
    // SAFETY: fcntl on an open descriptor with an integer argument.
    if unsafe { libc::fcntl(memory.as_raw_fd(), libc::F_ADD_SEALS, seals) } == -1 {
        return Err(std::io::Error::last_os_error());
    }
    Ok(memory)
}

#[cfg(target_os = "linux")]
fn create_memory_file(
    name: &std::ffi::CStr,
    executable: bool,
    flags: libc::c_uint,
) -> std::io::Result<std::fs::File> {
    use std::os::fd::FromRawFd;
    let kind = if executable {
        libc::MFD_EXEC
    } else {
        libc::MFD_NOEXEC_SEAL
    };
    let flags = libc::MFD_CLOEXEC | flags;
    // SAFETY: `name` is a C string; the flags are those of `memfd_create(2)`.
    let mut fd = unsafe { libc::memfd_create(name.as_ptr(), flags | kind) };
    // A kernel older than these flags refuses them, and makes files that can run without them
    if fd == -1 && std::io::Error::last_os_error().raw_os_error() == Some(libc::EINVAL) {
        // SAFETY: as above
        fd = unsafe { libc::memfd_create(name.as_ptr(), flags) };
    }
    if fd == -1 {
        return Err(std::io::Error::last_os_error());
    }
    // SAFETY: `fd` was just created and is owned by nothing else.
    Ok(unsafe { std::fs::File::from_raw_fd(fd) })
}

/// Copies the `len` bytes of `from` at `at` to `to`, in the kernel where it can. Their SHA-256 is
/// not compared: like the code of any executable, what is stored as it is in one is run as it is
/// (`docs/spec/build.md` 6.11), and reading it here would slow every start down.
#[cfg(target_os = "linux")]
pub fn copy_range(
    mut from: &std::fs::File,
    at: u64,
    len: u64,
    to: &mut std::fs::File,
) -> std::io::Result<()> {
    use std::io::{Read, Seek, SeekFrom};
    from.seek(SeekFrom::Start(at))?;
    if std::io::copy(&mut from.take(len), to)? != len {
        return Err(std::io::ErrorKind::UnexpectedEof.into());
    }
    Ok(())
}

/// Whether machine code can be mapped from `file`, which a policy of the system may forbid.
#[cfg(target_os = "linux")]
pub fn can_map_code(file: &std::fs::File) -> bool {
    use std::os::fd::AsRawFd;
    let protection = libc::PROT_READ | libc::PROT_EXEC;
    // SAFETY: a new private mapping of an open file, which nothing reads, unmapped at once.
    unsafe {
        let at = libc::mmap(
            std::ptr::null_mut(),
            1,
            protection,
            libc::MAP_PRIVATE,
            file.as_raw_fd(),
            0,
        );
        at != libc::MAP_FAILED && libc::munmap(at, 1) == 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Only the bytes the content was made of are taken.
    #[test]
    fn other_bytes_are_refused() {
        let packed = |b: &[u8]| shiguredo_zstd::encoder::encode(b).expect("compressed");
        let content = Content::of(b"the runtime");
        assert_eq!(
            content.unpack(&packed(b"the runtime")),
            Some(b"the runtime".to_vec())
        );
        assert_eq!(content.unpack(&packed(b"the RUNTIME")), None);
        assert_eq!(content.unpack(b"not compressed"), None);
    }
}
