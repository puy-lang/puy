//! The parts of an executable whose program uses prebuilt extensions (`docs/spec/build.md` 6.11):
//! what `puy build` attaches in place of a `.puyc`, in the same place (the footer of ELF, the
//! section of PE and Mach-O).
//!
//! It starts with a header of 24 bytes (little-endian): the magic `PUYPARTS`, the version (u32),
//! the number of the parts (u32) and the length of the header with the table and the names that
//! follow it (u64). The table has an entry of 88 bytes for each part: what it is (u32), whether it
//! is compressed (u32), the version of glibc it needs (u32: the major version times 65536 plus the
//! minor one, 0 for none), a reserved u32 (0), its offset from the start of the parts and its
//! length (u64 each), its length and SHA-256 once it is unpacked (u64, 32 bytes), and the offset
//! and length (u64 each) of its name. The contents follow, each aligned to 8 bytes.

use std::io::{Read, Seek};

use super::read_range;

/// The first 8 bytes of the parts.
pub const MAGIC: &[u8; 8] = b"PUYPARTS";

/// The version `puy build` writes and `puy-stub` and the runtime read.
pub const VERSION: u32 = 1;

const HEADER_LEN: usize = 24;
const ENTRY_LEN: usize = 88;
const ALIGN: usize = 8;

/// The most bytes the header, the table and the names may take: more is a broken file.
const MAX_HEAD: u64 = 1024 * 1024;

/// The folder next to the executable that holds the libraries of [`Kind::Separate`].
pub const SEPARATE_FOLDER: &str = "extensions";

/// The name of the file of a library of [`Kind::Separate`] in [`SEPARATE_FOLDER`]: that of the
/// extension `name` with the ending of the libraries of `os`, as `std::env::consts::OS` names it.
pub fn separate_file(name: &str, os: &str) -> String {
    let suffix = match os {
        "windows" => ".dll",
        "macos" => ".dylib",
        _ => ".so",
    };
    format!("{name}{suffix}")
}

const BROKEN: &str = "the parts of the program are broken";

/// What a part is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// The `.puyc`; never compressed
    Program = 1,
    /// The shared library of a prebuilt extension, named after the extension
    Library = 2,
    /// The runtime, for `puy-stub` to start
    Runtime = 3,
    /// The dynamic loader (which is also the libc) of the runtime, for musl
    Loader = 4,
    /// The library of the prebuilt extension of its name that is in a file of its own
    /// ([`separate_file`]): the part has no bytes
    Separate = 5,
}

/// A part to write.
#[derive(Debug, Clone)]
pub struct NewPart<'a> {
    pub kind: Kind,
    pub name: &'a str,
    /// The version of glibc it needs (major, minor)
    pub glibc: Option<(u16, u16)>,
    /// Its bytes as they are stored
    pub stored: &'a [u8],
    /// Whether `stored` is compressed with Zstandard
    pub packed: bool,
    /// Its length and SHA-256 once it is unpacked
    pub len: u64,
    pub sha256: [u8; 32],
}

/// A part of a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Part {
    pub kind: Kind,
    pub name: String,
    pub glibc: Option<(u16, u16)>,
    /// Where its stored bytes are, from the start of the parts, and their length
    pub stored: (u64, u64),
    pub packed: bool,
    pub len: u64,
    pub sha256: [u8; 32],
}

/// The bytes of `parts`, in their order.
pub fn write(parts: &[NewPart]) -> Vec<u8> {
    let names_at = HEADER_LEN + parts.len() * ENTRY_LEN;
    let head_len = names_at + parts.iter().map(|p| p.name.len()).sum::<usize>();
    let mut out = Vec::new();
    out.extend_from_slice(MAGIC);
    out.extend_from_slice(&VERSION.to_le_bytes());
    out.extend_from_slice(&(parts.len() as u32).to_le_bytes());
    out.extend_from_slice(&(head_len as u64).to_le_bytes());
    let (mut name_at, mut at) = (names_at, head_len);
    for p in parts {
        at = at.next_multiple_of(ALIGN);
        let glibc = p.glibc.map_or(0, |(major, minor)| {
            u32::from(major) << 16 | u32::from(minor)
        });
        for v in [p.kind as u32, u32::from(p.packed), glibc, 0] {
            out.extend_from_slice(&v.to_le_bytes());
        }
        for v in [at as u64, p.stored.len() as u64, p.len] {
            out.extend_from_slice(&v.to_le_bytes());
        }
        out.extend_from_slice(&p.sha256);
        for v in [name_at, p.name.len()] {
            out.extend_from_slice(&(v as u64).to_le_bytes());
        }
        name_at += p.name.len();
        at += p.stored.len();
    }
    for p in parts {
        out.extend_from_slice(p.name.as_bytes());
    }
    for p in parts {
        out.resize(out.len().next_multiple_of(ALIGN), 0);
        out.extend_from_slice(p.stored);
    }
    out
}

/// Whether the attached program that starts with `start` is parts rather than a `.puyc`.
pub fn is_parts(start: &[u8]) -> bool {
    start.starts_with(MAGIC)
}

/// The parts at `start` of `file`, `len` bytes, or why they cannot be read.
pub fn read<F: Read + Seek>(file: &mut F, start: u64, len: u64) -> Result<Vec<Part>, String> {
    let head = read_range(file, start, len.min(HEADER_LEN as u64))?;
    let head_len = head_len(&head)?;
    if head_len > len.min(MAX_HEAD) {
        return Err(BROKEN.to_string());
    }
    Ok(parse(&read_range(file, start, head_len)?, len)?)
}

/// The length of the header with the table and the names, from the header.
fn head_len(header: &[u8]) -> Result<u64, &'static str> {
    if !is_parts(header) || header.len() < HEADER_LEN {
        return Err(BROKEN);
    }
    if u32_at(header, 8) != VERSION {
        return Err("unknown version of the parts of the program");
    }
    let len = u64_at(header, 16);
    if len < HEADER_LEN as u64 {
        return Err(BROKEN);
    }
    Ok(len)
}

/// The parts of `head` (the header, the table and the names) of parts of `len` bytes.
fn parse(head: &[u8], len: u64) -> Result<Vec<Part>, &'static str> {
    let count = u32_at(head, 12) as usize;
    let names_at = count
        .checked_mul(ENTRY_LEN)
        .and_then(|n| n.checked_add(HEADER_LEN))
        .filter(|&n| n <= head.len())
        .ok_or(BROKEN)?;
    head[HEADER_LEN..names_at]
        .as_chunks::<ENTRY_LEN>()
        .0
        .iter()
        .map(|e| {
            let kind = match u32_at(e, 0) {
                1 => Kind::Program,
                2 => Kind::Library,
                3 => Kind::Runtime,
                4 => Kind::Loader,
                5 => Kind::Separate,
                _ => return Err(BROKEN),
            };
            let packed = match u32_at(e, 4) {
                0 => false,
                1 => true,
                _ => return Err(BROKEN),
            };
            let glibc = u32_at(e, 8);
            let stored = (u64_at(e, 16), u64_at(e, 24));
            if stored.0 < head.len() as u64
                || stored.0.checked_add(stored.1).is_none_or(|end| end > len)
                || (!packed && stored.1 != u64_at(e, 32))
                || u32_at(e, 12) != 0
            {
                return Err(BROKEN);
            }
            let range = |at: u64, n: u64| {
                let at = usize::try_from(at).ok()?;
                head.get(at..at.checked_add(usize::try_from(n).ok()?)?)
            };
            let name = range(u64_at(e, 72), u64_at(e, 80)).ok_or(BROKEN)?;
            Ok(Part {
                kind,
                name: std::str::from_utf8(name).map_err(|_| BROKEN)?.to_string(),
                glibc: (glibc != 0).then_some(((glibc >> 16) as u16, glibc as u16)),
                stored,
                packed,
                len: u64_at(e, 32),
                sha256: e[40..72].try_into().expect("32 bytes"),
            })
        })
        .collect()
}

fn u32_at(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(b[at..at + 4].try_into().expect("4 bytes"))
}

fn u64_at(b: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(b[at..at + 8].try_into().expect("8 bytes"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    /// A program and a compressed library that needs glibc 2.34.
    fn example() -> Vec<u8> {
        let part = |kind, name: &'static str, stored: &'static [u8]| NewPart {
            kind,
            name,
            glibc: None,
            stored,
            packed: false,
            len: stored.len() as u64,
            sha256: [7; 32],
        };
        write(&[
            part(Kind::Program, "", b"PUYC-x"),
            NewPart {
                glibc: Some((2, 34)),
                packed: true,
                len: 1000,
                ..part(Kind::Library, "sensor", b"packed")
            },
        ])
    }

    // The documented bytes: the header, an entry of 88 bytes a part, the names, and the contents
    // at multiples of 8.
    #[test]
    fn parts_round_trip() {
        let b = example();
        assert_eq!(&b[..12], b"PUYPARTS\x01\0\0\0");
        assert_eq!(&b[12..24], &[2, 0, 0, 0, 206, 0, 0, 0, 0, 0, 0, 0]);
        assert_eq!(&b[200..206], b"sensor");
        assert_eq!(&b[208..214], b"PUYC-x");
        assert_eq!(&b[216..], b"packed");
        let mut file = b"before".to_vec();
        file.extend_from_slice(&b);
        let parts = read(&mut Cursor::new(file), 6, b.len() as u64).unwrap();
        let part = |kind, name: &str, stored, packed: bool, len| Part {
            kind,
            name: name.to_string(),
            glibc: packed.then_some((2, 34)),
            stored,
            packed,
            len,
            sha256: [7; 32],
        };
        assert_eq!(
            parts,
            [
                part(Kind::Program, "", (208, 6), false, 6),
                part(Kind::Library, "sensor", (216, 6), true, 1000),
            ]
        );
    }

    // What does not fit in the file, or is not known, is refused.
    #[test]
    fn broken_parts_are_refused() {
        let whole = example();
        let read_all = |b: &[u8]| read(&mut Cursor::new(b.to_vec()), 0, b.len() as u64);
        for (at, value) in [
            (12, 255u8), // The number of the parts
            (16, 0),     // The length of the head, less than its fields
            (18, 255),   // The same, more than the file has
            (24, 9),     // What the first part is
            (28, 2),     // How it is stored
            (36, 1),     // The reserved field
            (41, 9),     // Where it is
            (49, 9),     // Its length
            (56, 7),     // Its length once unpacked, of one that is not packed
            (97, 9),     // Where its name is
        ] {
            let mut b = whole.clone();
            b[at] = value;
            assert_eq!(read_all(&b), Err(BROKEN.to_string()), "{at}");
        }
        let mut version = whole.clone();
        version[8] = 2;
        assert_eq!(
            read_all(&version),
            Err("unknown version of the parts of the program".to_string())
        );
        for len in 0..whole.len() {
            assert!(read_all(&whole[..len]).is_err(), "{len}");
        }
    }
}
