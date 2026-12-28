//! The executables whose program uses prebuilt extensions (`docs/spec/build.md` 6.11): the
//! libraries go into the executable with the program and the runtime that loads them, or stay in
//! files next to it, which the executable names.

use std::borrow::Cow;

use puy_host::payload::parts::{self, Kind, NewPart};

use crate::Target;

/// The library of a prebuilt extension.
#[derive(Clone, Copy)]
pub struct Library<'a> {
    /// The name of the extension
    pub name: &'a str,
    pub glibc: Option<(u16, u16)>,
    pub bytes: &'a [u8],
}

/// What an executable is made of.
pub struct Linked<'a> {
    pub target: Target<'a>,
    /// The runtime, which loads libraries
    pub runtime: &'a [u8],
    /// The dynamic loader the runtime is started with: musl's, which few systems have
    pub loader: Option<&'a [u8]>,
    pub puyc: &'a [u8],
    pub libraries: &'a [Library<'a>],
    /// Whether the libraries are in files of their own: the executable has their names only
    pub separate: bool,
    /// The stub that starts the runtime: needed with `loader` or `compress`
    pub stub: &'a [u8],
    pub compress: bool,
}

impl Linked<'_> {
    /// The executable: the runtime itself with the program and the libraries attached, or the
    /// stub with all of them.
    pub fn make(self) -> Result<Vec<u8>, Failure> {
        let through_stub = self.compress || self.loader.is_some();
        let own = |kind, bytes| {
            (
                kind,
                Library {
                    name: "",
                    glibc: None,
                    bytes,
                },
            )
        };
        let mut files = vec![own(Kind::Program, self.puyc)];
        if through_stub {
            files.push(own(Kind::Runtime, self.runtime));
            files.extend(self.loader.map(|l| own(Kind::Loader, l)));
        }
        files.extend(self.libraries.iter().map(|l| match self.separate {
            true => (Kind::Separate, Library { bytes: &[], ..*l }),
            false => (Kind::Library, *l),
        }));
        // The runtime reads the program without unpacking it
        let stored: Vec<Cow<[u8]>> = files
            .iter()
            .map(|(kind, file)| {
                if self.compress && !matches!(kind, Kind::Program | Kind::Separate) {
                    crate::compress::pack(file.bytes)
                        .map(Cow::Owned)
                        .map_err(Failure::Compress)
                } else {
                    Ok(Cow::Borrowed(file.bytes))
                }
            })
            .collect::<Result<_, _>>()?;
        let new: Vec<NewPart> = files
            .iter()
            .zip(&stored)
            .map(|((kind, file), stored)| NewPart {
                kind: *kind,
                name: file.name,
                glibc: file.glibc,
                stored,
                packed: matches!(stored, Cow::Owned(_)),
                len: file.bytes.len() as u64,
                sha256: crate::sha256(file.bytes),
            })
            .collect();
        let outer = if through_stub {
            self.stub
        } else {
            self.runtime
        };
        crate::make_executable(self.target, outer, &parts::write(&new)).map_err(Failure::Attach)
    }
}

/// Why an executable cannot be made.
#[derive(Debug)]
pub enum Failure {
    /// Something cannot be compressed
    Compress(String),
    /// The runtime, or the stub, does not take the program
    Attach(&'static str),
}

#[cfg(test)]
mod tests {
    use super::*;
    use puy_host::payload::{locate_in_file, parts::Part};
    use std::io::Cursor;

    /// What starts the executable of a program with one library, and its parts.
    fn made(loader: Option<&[u8]>, compress: bool, separate: bool) -> (Vec<u8>, Vec<Part>) {
        let executable = Linked {
            target: Target {
                name: "linux-x64",
                file_name: "app",
                windows_resources: None,
            },
            runtime: b"RUNTIME!",
            loader,
            puyc: b"PUYC",
            libraries: &[Library {
                name: "sensor",
                glibc: Some((2, 34)),
                bytes: b"library",
            }],
            separate,
            stub: b"THE STUB",
            compress,
        }
        .make()
        .unwrap();
        let outer = executable[..8].to_vec();
        let mut file = Cursor::new(executable);
        let (start, len) = locate_in_file(&mut file).unwrap().unwrap();
        (outer, parts::read(&mut file, start, len).unwrap())
    }

    // The runtime starts by itself, but for one that is compressed or needs its loader: the stub
    // starts that. The program is never compressed.
    #[test]
    fn the_stub_starts_what_cannot_start_by_itself() {
        use Kind::{Library, Loader, Program, Runtime};
        for (loader, compress, outer, kinds) in [
            (None, false, b"RUNTIME!", vec![Program, Library]),
            (None, true, b"THE STUB", vec![Program, Runtime, Library]),
            (
                Some(&b"loader"[..]),
                false,
                b"THE STUB",
                vec![Program, Runtime, Loader, Library],
            ),
        ] {
            let (found, parts) = made(loader, compress, false);
            assert_eq!(found, outer, "{kinds:?}");
            let found: Vec<Kind> = parts.iter().map(|p| p.kind).collect();
            assert_eq!(found, kinds);
            for p in parts {
                assert_eq!(p.packed, compress && p.kind != Program, "{:?}", p.kind);
            }
        }
    }

    // A library in a file of its own is named, with what it needs, and has no bytes, also in a
    // compressed executable.
    #[test]
    fn a_separate_library_is_only_named() {
        for compress in [false, true] {
            let (_, parts) = made(None, compress, true);
            let library = parts.last().expect("the library");
            assert_eq!(library.kind, Kind::Separate, "{compress}");
            assert_eq!(library.name, "sensor", "{compress}");
            assert_eq!(library.glibc, Some((2, 34)), "{compress}");
            assert_eq!((library.len, library.packed), (0, false), "{compress}");
        }
    }
}
