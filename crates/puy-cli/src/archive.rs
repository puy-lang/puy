//! The archives of packages (`docs/spec/packages.md` 6.3): `tar` (ustar) and `gzip`, read whole
//! into memory and never extracted to the disk (`docs/design/packages.md` 6.4, 6.8). The releases
//! of puy for Windows are ZIP archives (`docs/spec/build.md` 8.2), which are only read.

use std::collections::BTreeMap;

/// The most bytes the files of an archive may hold, decompressed (`docs/spec/packages.md` 6.3).
pub const MAX_BYTES: usize = 64 * 1024 * 1024;
/// The most files an archive may hold.
pub const MAX_FILES: usize = 10_000;

/// The files of an archive, by their path from the root of the package (`/` between the parts).
#[derive(Debug, Default)]
pub struct Archive {
    pub files: BTreeMap<String, Vec<u8>>,
}

/// The SHA-256 of `bytes` in lowercase hexadecimal.
pub fn sha256_hex(bytes: &[u8]) -> String {
    let digest = ring::digest::digest(&ring::digest::SHA256, bytes);
    digest.as_ref().iter().map(|b| format!("{b:02x}")).collect()
}

const BLOCK: usize = 512;

/// A field of a header as text, up to its first zero byte.
fn field(header: &[u8], at: usize, len: usize) -> &[u8] {
    let f = &header[at..at + len];
    match f.iter().position(|&b| b == 0) {
        Some(end) => &f[..end],
        None => f,
    }
}

/// An octal number field (spaces and zeros may end it).
fn octal(header: &[u8], at: usize, len: usize) -> Option<u64> {
    let f = field(header, at, len);
    let digits: Vec<u8> = f
        .iter()
        .copied()
        .skip_while(|&b| b == b' ')
        .take_while(|&b| b != b' ')
        .collect();
    if digits.is_empty() {
        return Some(0);
    }
    let mut n: u64 = 0;
    for d in digits {
        if !(b'0'..=b'7').contains(&d) {
            return None;
        }
        n = n.checked_mul(8)?.checked_add(u64::from(d - b'0'))?;
    }
    Some(n)
}

/// Whether `path` stays inside the package: relative, without `.`, `..` or empty parts.
pub(crate) fn safe_path(path: &str) -> bool {
    !path.is_empty()
        && !path.starts_with('/')
        && !path.contains('\\')
        && !path.contains(':')
        && path
            .split('/')
            .all(|p| !p.is_empty() && p != "." && p != "..")
}

/// The `len` bytes of `bytes` at `at`.
fn part(bytes: &[u8], at: usize, len: usize) -> Option<&[u8]> {
    bytes.get(at..at.checked_add(len)?)
}

/// The number of `len` bytes (at most 4) at `at`, the lowest byte first (ZIP).
fn number(bytes: &[u8], at: usize, len: usize) -> Option<usize> {
    let digits = part(bytes, at, len)?.iter().rev();
    Some(digits.fold(0, |n, &b| n << 8 | usize::from(b)))
}

impl Archive {
    /// Reads a `.tar.gz`. Fails with an English reason for what is not an archive of regular
    /// files inside the package (absolute paths, `..`, links, devices) and past the limits.
    pub fn read(bytes: &[u8]) -> Result<Archive, String> {
        Archive::read_limited(bytes, MAX_BYTES)
    }

    /// Reads a `.tar.gz` as [`Archive::read`] does, with `max_bytes` for the files in the place
    /// of [`MAX_BYTES`] (the archives of the runtimes; `docs/spec/build.md` 8.6).
    pub fn read_limited(bytes: &[u8], max_bytes: usize) -> Result<Archive, String> {
        let tar = puy_stdlib_ext::gzip::decompress(bytes, max_bytes + MAX_FILES * 2 * BLOCK)?;
        let mut files = BTreeMap::new();
        let mut total = 0usize;
        let mut at = 0;
        while at + BLOCK <= tar.len() {
            let header = &tar[at..at + BLOCK];
            if header.iter().all(|&b| b == 0) {
                break;
            }
            let sum: u64 = header
                .iter()
                .enumerate()
                .map(|(i, &b)| u64::from(if (148..156).contains(&i) { b' ' } else { b }))
                .sum();
            if octal(header, 148, 8) != Some(sum) {
                return Err("damaged tar header (checksum mismatch)".to_string());
            }
            let size = octal(header, 124, 12)
                .and_then(|s| usize::try_from(s).ok())
                .ok_or("damaged tar header (size)")?;
            let name = String::from_utf8_lossy(field(header, 0, 100)).into_owned();
            let prefix = String::from_utf8_lossy(field(header, 345, 155)).into_owned();
            let path = if prefix.is_empty() {
                name
            } else {
                format!("{prefix}/{name}")
            };
            let data_at = at + BLOCK;
            let end = data_at
                .checked_add(size)
                .filter(|&e| e <= tar.len())
                .ok_or("unexpected end of the tar data")?;
            match header[156] {
                b'0' | 0 => {
                    if !safe_path(&path) {
                        return Err(format!("`{path}` is not a path inside the package"));
                    }
                    total += size;
                    if total > max_bytes {
                        return Err(format!("its files hold more than {max_bytes} bytes"));
                    }
                    if files.len() == MAX_FILES {
                        return Err(format!("it holds more than {MAX_FILES} files"));
                    }
                    if files
                        .insert(path.clone(), tar[data_at..end].to_vec())
                        .is_some()
                    {
                        return Err(format!("`{path}` appears twice"));
                    }
                }
                b'5' => {
                    let dir = path.trim_end_matches('/');
                    if !safe_path(dir) {
                        return Err(format!("`{path}` is not a path inside the package"));
                    }
                }
                // A global header of `git archive` (the commit) says nothing about the files
                b'g' => {}
                b'1' | b'2' => return Err(format!("`{path}` is a link")),
                _ => return Err(format!("`{path}` is not a regular file")),
            }
            at = data_at + size.div_ceil(BLOCK) * BLOCK;
        }
        Ok(Archive { files })
    }

    /// Reads a ZIP archive as [`Archive::read_limited`] reads a `.tar.gz`: files that are stored or
    /// deflated, without encryption, ZIP64 or a second disk.
    pub fn read_zip(bytes: &[u8], max_bytes: usize) -> Result<Archive, String> {
        const END: &[u8] = b"PK\x05\x06";
        const END_LEN: usize = 22;
        const ENTRY: &[u8] = b"PK\x01\x02";
        const ENTRY_LEN: usize = 46;
        const LOCAL: &[u8] = b"PK\x03\x04";
        const LOCAL_LEN: usize = 30;
        let damaged = |what: &str| format!("damaged ZIP data ({what})");
        // The end of the list of the files is the last thing in the archive, before a comment
        let end = (0..=bytes.len().saturating_sub(END_LEN))
            .rev()
            .take(usize::from(u16::MAX) + 1)
            .find(|&at| {
                bytes[at..].starts_with(END)
                    && number(bytes, at + 20, 2)
                        .is_some_and(|comment| at + END_LEN + comment == bytes.len())
            })
            .ok_or("not a ZIP archive")?;
        let of_end = |at, len| number(bytes, end + at, len).expect("the record is whole");
        let (disks, count, mut at) = (of_end(4, 4), of_end(10, 2), of_end(16, 4));
        if disks != 0 || count == 0xffff || at == 0xffff_ffff {
            return Err("a ZIP archive of this kind is not supported".to_string());
        }
        let mut files = BTreeMap::new();
        let mut total = 0;
        for _ in 0..count {
            let entry = part(&bytes[..end], at, ENTRY_LEN)
                .filter(|e| e.starts_with(ENTRY))
                .ok_or_else(|| damaged("the list of the files"))?;
            let of_entry = |at, len| number(entry, at, len).expect("the header is whole");
            let name_len = of_entry(28, 2);
            let name = part(&bytes[..end], at + ENTRY_LEN, name_len)
                .and_then(|n| std::str::from_utf8(n).ok())
                .ok_or_else(|| damaged("the name of a file"))?;
            at += ENTRY_LEN + name_len + of_entry(30, 2) + of_entry(32, 2);
            let path = name.strip_suffix('/').unwrap_or(name);
            if !safe_path(path) {
                return Err(format!("`{name}` is not a path inside the package"));
            }
            // The type of the file, when the archive was made on Unix
            if of_entry(5, 1) == 3 {
                match of_entry(38, 4) >> 28 {
                    0 | 0o4 | 0o10 => {}
                    0o12 => return Err(format!("`{name}` is a link")),
                    _ => return Err(format!("`{name}` is not a regular file")),
                }
            }
            if path != name {
                continue;
            }
            let (flags, method) = (of_entry(8, 2), of_entry(10, 2));
            let (packed, size) = (of_entry(20, 4), of_entry(24, 4));
            if flags & 1 != 0 {
                return Err(format!("`{name}` is encrypted"));
            }
            total = size.saturating_add(total);
            if total > max_bytes {
                return Err(format!("its files hold more than {max_bytes} bytes"));
            }
            if files.len() == MAX_FILES {
                return Err(format!("it holds more than {MAX_FILES} files"));
            }
            // The header before the data has the name once more, and its own extra fields
            let local = of_entry(42, 4);
            let header = part(bytes, local, LOCAL_LEN)
                .filter(|h| h.starts_with(LOCAL) && number(h, 26, 2) == Some(name_len))
                .filter(|_| part(bytes, local + LOCAL_LEN, name_len) == Some(name.as_bytes()))
                .ok_or_else(|| damaged(&format!("the header of `{name}`")))?;
            let extra = number(header, 28, 2).expect("the header is whole");
            let data = part(bytes, local + LOCAL_LEN + name_len + extra, packed)
                .ok_or("unexpected end of the ZIP data")?;
            let data = match method {
                0 => data.to_vec(),
                8 => match puy_stdlib_ext::gzip::inflate(data, size) {
                    Ok((out, used)) if used == packed => out,
                    // Damaged data, or more of it than the list of the files says
                    _ => return Err(damaged(&format!("the data of `{name}`"))),
                },
                _ => {
                    return Err(format!(
                        "`{name}` is compressed in a way that is not supported"
                    ));
                }
            };
            if data.len() != size {
                return Err(damaged(&format!("the size of `{name}`")));
            }
            if number(entry, 16, 4) != Some(puy_stdlib_ext::gzip::crc32(&data) as usize) {
                return Err(damaged(&format!("the checksum of `{name}`")));
            }
            if files.insert(name.to_string(), data).is_some() {
                return Err(format!("`{name}` appears twice"));
            }
        }
        if at != end {
            return Err(damaged("the list of the files"));
        }
        Ok(Archive { files })
    }

    /// Writes the archive as a `.tar.gz`: the files in name order, with fixed times, owners and
    /// modes, so that the same files give the same bytes in versions of `puy` with the same
    /// compressor (`docs/spec/packages.md` 6.3).
    pub fn write(&self) -> Result<Vec<u8>, String> {
        let mut tar = Vec::new();
        for (path, data) in &self.files {
            let (prefix, name) =
                split_name(path).ok_or_else(|| format!("`{path}` is too long for an archive"))?;
            let mut h = [0u8; BLOCK];
            h[..name.len()].copy_from_slice(name.as_bytes());
            h[100..108].copy_from_slice(b"0000644\0");
            h[108..116].copy_from_slice(b"0000000\0");
            h[116..124].copy_from_slice(b"0000000\0");
            h[124..136].copy_from_slice(format!("{:011o}\0", data.len()).as_bytes());
            h[136..148].copy_from_slice(b"00000000000\0");
            h[156] = b'0';
            h[257..263].copy_from_slice(b"ustar\0");
            h[263..265].copy_from_slice(b"00");
            h[345..345 + prefix.len()].copy_from_slice(prefix.as_bytes());
            h[148..156].copy_from_slice(b"        ");
            let sum: u32 = h.iter().map(|&b| u32::from(b)).sum();
            h[148..156].copy_from_slice(format!("{sum:06o}\0 ").as_bytes());
            tar.extend_from_slice(&h);
            tar.extend_from_slice(data);
            tar.resize(tar.len().div_ceil(BLOCK) * BLOCK, 0);
        }
        tar.resize(tar.len() + 2 * BLOCK, 0);
        Ok(puy_stdlib_ext::gzip::compress(&tar))
    }
}

/// Splits a path into the `prefix` and `name` fields of a ustar header.
fn split_name(path: &str) -> Option<(&str, &str)> {
    if path.len() <= 100 {
        return Some(("", path));
    }
    path.match_indices('/')
        .map(|(i, _)| (&path[..i], &path[i + 1..]))
        .find(|(p, n)| p.len() <= 155 && n.len() <= 100 && !n.is_empty())
}

#[cfg(test)]
mod tests {
    use super::{Archive, sha256_hex};
    use std::collections::BTreeMap;

    fn archive(files: &[(&str, &str)]) -> Archive {
        Archive {
            files: files
                .iter()
                .map(|(p, d)| (p.to_string(), d.as_bytes().to_vec()))
                .collect(),
        }
    }

    // What `write` produces, `read` reads back, and the same files give the same bytes.
    #[test]
    fn round_trip_is_reproducible() {
        let long = format!("src/{}/Unit.pas", "Deep".repeat(30));
        let a = archive(&[
            ("puy.toml", "[package]\n"),
            ("src/Acme/Json.pas", "unit Acme.Json;"),
            (&long, "x"),
        ]);
        let bytes = a.write().expect("writable");
        assert_eq!(bytes, a.write().expect("writable"));
        let back = Archive::read(&bytes).expect("readable");
        assert_eq!(back.files, a.files);
    }

    // Paths that leave the package are refused when the archive is read.
    #[test]
    fn unsafe_paths_are_refused() {
        for path in ["/etc/passwd", "../x.pas", "src/../../x", "a//b", "c:/x"] {
            let bytes = archive(&[(path, "x")]).write().expect("writable");
            assert!(Archive::read(&bytes).is_err(), "{path}");
        }
    }

    // The SHA-256 is the one of the standard test vector for "abc".
    #[test]
    fn sha256_of_abc() {
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    /// A file of a ZIP archive of the tests.
    #[derive(Clone)]
    struct Zipped {
        name: &'static str,
        data: &'static [u8],
        deflated: bool,
        /// The system that made it (3: Unix) and its attributes there
        made_by: (u8, u32),
    }

    fn zipped(name: &'static str, data: &'static [u8]) -> Zipped {
        Zipped {
            name,
            data,
            deflated: true,
            made_by: (0, 0x20),
        }
    }

    /// A ZIP archive of `files`, as 7-Zip lays it out.
    fn zip(files: &[Zipped]) -> Vec<u8> {
        let (mut out, mut list) = (Vec::new(), Vec::new());
        for f in files {
            let packed = if f.deflated {
                let member = puy_stdlib_ext::gzip::compress(f.data);
                // Without the header and the trailer of gzip
                member[10..member.len() - 8].to_vec()
            } else {
                f.data.to_vec()
            };
            let method: u16 = if f.deflated { 8 } else { 0 };
            // Of both headers: the version needed, the flags, the method, the time and the date
            let mut common = vec![20, 0, 0, 0];
            common.extend(method.to_le_bytes());
            common.extend([0; 4]);
            common.extend(puy_stdlib_ext::gzip::crc32(f.data).to_le_bytes());
            for size in [packed.len(), f.data.len()] {
                common.extend((size as u32).to_le_bytes());
            }
            common.extend((f.name.len() as u16).to_le_bytes());
            let at = out.len() as u32;
            out.extend(b"PK\x03\x04");
            out.extend(&common);
            // An extra field of 5 bytes in this header only
            out.extend([5, 0]);
            out.extend(f.name.as_bytes());
            out.extend([1, 0, 1, 0, 9]);
            out.extend(packed);
            list.extend(b"PK\x01\x02");
            list.extend([20, f.made_by.0]);
            list.extend(&common);
            list.extend([0; 8]);
            list.extend(f.made_by.1.to_le_bytes());
            list.extend(at.to_le_bytes());
            list.extend(f.name.as_bytes());
        }
        let at = out.len() as u32;
        let count = (files.len() as u16).to_le_bytes();
        out.extend(&list);
        out.extend(b"PK\x05\x06\0\0\0\0");
        out.extend(count);
        out.extend(count);
        out.extend((list.len() as u32).to_le_bytes());
        out.extend(at.to_le_bytes());
        out.extend([0, 0]);
        out
    }

    fn zip_error(bytes: &[u8]) -> String {
        Archive::read_zip(bytes, 1000).expect_err("not readable")
    }

    // The files of a ZIP archive are read, stored and deflated; the folders are no files.
    #[test]
    fn zip_files() {
        let folder = Zipped {
            deflated: false,
            ..zipped("puy/", b"")
        };
        let stored = Zipped {
            deflated: false,
            ..zipped("puy/puy.exe", b"MZ")
        };
        let mut bytes = zip(&[folder, stored, zipped("puy/LICENSE", &[b'x'; 900])]);
        let expected = archive(&[("puy/puy.exe", "MZ"), ("puy/LICENSE", &"x".repeat(900))]);
        let read = Archive::read_zip(&bytes, 1000).expect("readable");
        assert_eq!(read.files, expected.files);
        // With a comment at the end
        let n = bytes.len();
        bytes[n - 2] = 3;
        bytes.extend(b"abc");
        let read = Archive::read_zip(&bytes, 1000).expect("readable");
        assert_eq!(read.files, expected.files);
    }

    // A ZIP archive with a name outside of it, a link, a file twice or too much data is refused.
    #[test]
    fn zip_files_that_are_refused() {
        for name in [
            "/etc/passwd",
            "../x",
            "a/../../x",
            "a\\b",
            "c:/x",
            "../",
            "/",
            "",
        ] {
            let expected = format!("`{name}` is not a path inside the package");
            assert_eq!(zip_error(&zip(&[zipped(name, b"x")])), expected);
        }
        let of_unix = |mode: u32| Zipped {
            made_by: (3, mode << 16),
            ..zipped("x", b"/etc")
        };
        assert_eq!(zip_error(&zip(&[of_unix(0o120777)])), "`x` is a link");
        assert_eq!(
            zip_error(&zip(&[of_unix(0o010644)])),
            "`x` is not a regular file"
        );
        assert!(Archive::read_zip(&zip(&[of_unix(0o100755)]), 1000).is_ok());
        let file = zipped("x", &[0; 600]);
        assert_eq!(
            zip_error(&zip(&[file.clone(), file.clone()])),
            "its files hold more than 1000 bytes"
        );
        let small = zipped("x", b"1");
        assert_eq!(
            zip_error(&zip(&[small.clone(), small])),
            "`x` appears twice"
        );
    }

    // No damage makes a ZIP archive read as something else, or stops puy: every byte changed, and
    // every length cut.
    #[test]
    fn damaged_zip_archives() {
        let bytes = zip(&[zipped("a/b", b"some text, some text"), zipped("a/c", b"")]);
        let whole = Archive::read_zip(&bytes, 1000).expect("readable").files;
        for len in 0..bytes.len() {
            assert!(Archive::read_zip(&bytes[..len], 1000).is_err(), "{len}");
        }
        for at in 0..bytes.len() {
            for bits in [0x01, 0x80, 0xff] {
                let mut damaged = bytes.clone();
                damaged[at] ^= bits;
                if let Ok(read) = Archive::read_zip(&damaged, 1000) {
                    // The name in one header only, or what is not read (as the times)
                    let data = |files: &BTreeMap<String, Vec<u8>>| -> Vec<Vec<u8>> {
                        files.values().cloned().collect()
                    };
                    assert_eq!(data(&read.files), data(&whole), "{at} {bits}");
                }
            }
        }
    }

    // What is wrong is said.
    #[test]
    fn reasons_of_damaged_zip_archives() {
        for bytes in [&b"MZ, not an archive at all"[..], b"PK\x05\x06", b""] {
            assert_eq!(zip_error(bytes), "not a ZIP archive", "{bytes:?}");
        }
        let bytes = zip(&[zipped("abc", b"text")]);
        let list = bytes.windows(4).position(|w| w == b"PK\x01\x02").unwrap();
        for (at, value, why) in [
            (0, 0, "damaged ZIP data (the header of `abc`)"),
            (30, b'x', "damaged ZIP data (the header of `abc`)"),
            (list, 0, "damaged ZIP data (the list of the files)"),
            (list + 8, 1, "`abc` is encrypted"),
            (
                list + 10,
                9,
                "`abc` is compressed in a way that is not supported",
            ),
            (list + 16, 0, "damaged ZIP data (the checksum of `abc`)"),
            (list + 20, 99, "unexpected end of the ZIP data"),
            (list + 24, 5, "damaged ZIP data (the size of `abc`)"),
            (list + 24, 3, "damaged ZIP data (the data of `abc`)"),
            (list + 46, 0xff, "damaged ZIP data (the name of a file)"),
            (
                bytes.len() - 18,
                1,
                "a ZIP archive of this kind is not supported",
            ),
        ] {
            let mut damaged = bytes.clone();
            damaged[at] = value;
            assert_eq!(zip_error(&damaged), why, "{at}");
        }
    }
}
