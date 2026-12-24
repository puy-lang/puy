//! The archives of packages (`docs/spec/packages.md` 6.3): `tar` (ustar) and `gzip`, read whole
//! into memory and never extracted to the disk (`docs/design/packages.md` 6.4, 6.8).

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
}
