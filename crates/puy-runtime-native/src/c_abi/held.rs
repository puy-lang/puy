//! Loading the libraries an executable or a package holds (`docs/spec/build.md` 6.11): from a
//! file in memory on Linux, and from the cache on the other systems and where that cannot be used.
//! One in a file of its own next to the executable is loaded from there.

use std::fs::File;
use std::path::Path;

use puy_core::ext::Extension;
use puy_unpack::{Content, cache};

use super::load::{LoadError, LoadFailure, load_file};

/// The library of a prebuilt extension.
pub struct Library<'a> {
    /// The name of the extension, for the messages
    pub name: &'a str,
    /// The version of glibc it needs
    pub glibc: Option<(u16, u16)>,
    pub content: Content,
    pub stored: Stored<'a>,
}

/// Where the bytes of a library are.
pub enum Stored<'a> {
    Bytes(&'a [u8]),
    /// Compressed with Zstandard
    Packed(&'a [u8]),
    /// In a file, from this offset
    File(&'a File, u64),
    /// The library is this file, which may differ from `content`: its user may have signed it
    Separate(&'a Path),
}

/// Loads `library` and returns the extensions it registers. It stays loaded until the process
/// ends. Call it before the first isolate that uses it is made.
pub fn load_library(library: &Library) -> Result<Vec<&'static Extension>, LoadError> {
    library.load().map_err(|failure| LoadError {
        path: match library.stored {
            Stored::Separate(path) => path.to_path_buf(),
            _ => library.name.into(),
        },
        failure,
    })
}

/// The version of glibc of this process.
#[cfg(all(target_os = "linux", target_env = "gnu"))]
fn glibc() -> Option<(u16, u16)> {
    // SAFETY: a C string that stays
    let text = unsafe { std::ffi::CStr::from_ptr(libc::gnu_get_libc_version()) };
    let mut numbers = text.to_str().ok()?.split('.').map(|n| n.parse().ok());
    Some((numbers.next()??, numbers.next()??))
}

#[cfg(not(all(target_os = "linux", target_env = "gnu")))]
fn glibc() -> Option<(u16, u16)> {
    None
}

/// What is missing for a library that needs the version `needed` of glibc where it is `ours`.
fn unmet_glibc(needed: Option<(u16, u16)>, ours: Option<(u16, u16)>) -> Option<LoadFailure> {
    let (needed, ours) = (needed?, ours?);
    (needed > ours).then(|| {
        LoadFailure::Version(format!(
            "glibc {}.{} or later, and this system has glibc {}.{}",
            needed.0, needed.1, ours.0, ours.1
        ))
    })
}

impl Library<'_> {
    fn load(&self) -> Result<Vec<&'static Extension>, LoadFailure> {
        if let Some(unmet) = unmet_glibc(self.glibc, glibc()) {
            return Err(unmet);
        }
        if let Stored::Separate(path) = self.stored {
            return load_file(path);
        }
        #[cfg(target_os = "linux")]
        if let Some(memory) = self.in_memory()? {
            use std::os::fd::IntoRawFd;
            // Never closed: the loader tells the libraries apart by their paths, and the next one
            // would get the same number
            let path = format!("/proc/self/fd/{}", memory.into_raw_fd());
            return load_file(Path::new(&path));
        }
        let dir = cache::dir("the extension").map_err(LoadFailure::File)?;
        let path = cache::file(&dir, &self.content, std::env::consts::DLL_SUFFIX, || {
            self.bytes()
        })
        .map_err(|e| match e {
            cache::Failure::Content(why) => why,
            cache::Failure::Write(why) => LoadFailure::File(format!(
                "{why} (set `{}` to a writable folder)",
                cache::FOLDER_VAR
            )),
        })?;
        load_file(&path)
    }

    /// The library as a file in memory, or `None` where one cannot be made or loaded.
    #[cfg(target_os = "linux")]
    fn in_memory(&self) -> Result<Option<File>, LoadFailure> {
        // Without `/proc`, its descriptor has no path
        if !Path::new("/proc/self/fd").is_dir() {
            return Ok(None);
        }
        let Ok(mut memory) = puy_unpack::memory_file(c"puy-extension", false) else {
            return Ok(None);
        };
        let written = match self.stored {
            Stored::File(file, at) => {
                puy_unpack::copy_range(file, at, self.content.len, &mut memory)
            }
            Stored::Bytes(bytes) => std::io::Write::write_all(&mut memory, bytes),
            Stored::Packed(_) => std::io::Write::write_all(&mut memory, &self.bytes()?),
            Stored::Separate(_) => unreachable!("loaded from its own file"),
        };
        Ok((written.is_ok() && puy_unpack::can_map_code(&memory)).then_some(memory))
    }

    /// The bytes to put into the cache, which are checked.
    fn bytes(&self) -> Result<Vec<u8>, LoadFailure> {
        let broken = || LoadFailure::File("the copy in the executable is broken".to_string());
        match self.stored {
            Stored::Bytes(bytes) => Some(bytes.to_vec())
                .filter(|b| Content::of(b) == self.content)
                .ok_or_else(broken),
            Stored::Packed(packed) => self.content.unpack(packed).ok_or_else(broken),
            Stored::File(mut file, at) => {
                puy_host::payload::read_range(&mut file, at, self.content.len)
                    .ok()
                    .filter(|b| Content::of(b) == self.content)
                    .ok_or_else(broken)
            }
            Stored::Separate(_) => unreachable!("loaded from its own file"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // A library that needs a newer glibc is refused with both versions, compared as numbers.
    #[test]
    fn newer_glibc_is_refused() {
        assert_eq!(unmet_glibc(Some((2, 9)), Some((2, 28))), None);
        assert_eq!(unmet_glibc(Some((2, 28)), Some((2, 28))), None);
        assert_eq!(unmet_glibc(None, Some((2, 28))), None);
        assert_eq!(unmet_glibc(Some((2, 34)), None), None);
        assert_eq!(
            unmet_glibc(Some((2, 34)), Some((2, 28))),
            Some(LoadFailure::Version(
                "glibc 2.34 or later, and this system has glibc 2.28".to_string()
            ))
        );
    }
}
