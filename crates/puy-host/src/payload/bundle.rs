//! The program of a compressed executable (`docs/spec/build.md` 7): what `puy build --compress`
//! attaches to `puy-stub` in place of a `.puyc`, in the same place a runtime holds its program
//! (the footer of ELF, the section `.puy` of PE, the section `__PUY,__payload` of Mach-O).
//!
//! It starts with a header of 88 bytes (little-endian): the magic `PUYSTUB\0`, the version (u32)
//! and a reserved u32 (0), the length of the runtime (u64) and its SHA-256 (32 bytes), then the
//! offset and length (u64 each, from the start of the bundle) of the runtime compressed with
//! Zstandard and of the `.puyc`, which is not compressed. Both are aligned to 8 bytes.

/// The first 8 bytes of the bundle.
pub const MAGIC: &[u8; 8] = b"PUYSTUB\0";

/// The version of the bundle `puy build` writes and `puy-stub` and the runtime read.
pub const VERSION: u32 = 1;

/// The length of the header.
pub const HEADER_LEN: usize = 88;

/// The alignment of the parts after the header.
const ALIGN: usize = 8;

/// The header of a bundle.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Header {
    /// The length of the runtime once it is unpacked.
    pub runtime_len: u64,
    /// The SHA-256 of the runtime once it is unpacked.
    pub runtime_sha256: [u8; 32],
    /// Where the compressed runtime is in the bundle, and its length.
    pub packed: (u64, u64),
    /// Where the `.puyc` is in the bundle, and its length.
    pub puyc: (u64, u64),
}

/// The bundle of `packed` (the runtime compressed with Zstandard), the length and SHA-256 of
/// the runtime it unpacks to, and `puyc`.
pub fn write(packed: &[u8], runtime_len: u64, runtime_sha256: [u8; 32], puyc: &[u8]) -> Vec<u8> {
    let packed_at = HEADER_LEN;
    let puyc_at = (packed_at + packed.len()).next_multiple_of(ALIGN);
    let mut out = Vec::with_capacity(puyc_at + puyc.len());
    out.extend_from_slice(MAGIC);
    out.extend_from_slice(&VERSION.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&runtime_len.to_le_bytes());
    out.extend_from_slice(&runtime_sha256);
    for (at, len) in [(packed_at, packed.len()), (puyc_at, puyc.len())] {
        out.extend_from_slice(&(at as u64).to_le_bytes());
        out.extend_from_slice(&(len as u64).to_le_bytes());
    }
    debug_assert_eq!(out.len(), HEADER_LEN);
    out.extend_from_slice(packed);
    out.resize(puyc_at, 0);
    out.extend_from_slice(puyc);
    out
}

/// Whether the attached program `start` (its first bytes) is a bundle rather than a `.puyc`.
pub fn is_bundle(start: &[u8]) -> bool {
    start.starts_with(MAGIC)
}

/// The header of a bundle of `len` bytes that starts with `b`, or why it cannot be read.
pub fn parse(b: &[u8], len: u64) -> Result<Header, &'static str> {
    const BROKEN: &str = "the compressed program is broken";
    if !is_bundle(b) || b.len() < HEADER_LEN {
        return Err(BROKEN);
    }
    let u64_at = |at: usize| u64::from_le_bytes(b[at..at + 8].try_into().expect("8 bytes"));
    let version = u32::from_le_bytes(b[8..12].try_into().expect("4 bytes"));
    if version != VERSION {
        return Err("unknown version of the compressed program");
    }
    let header = Header {
        runtime_len: u64_at(16),
        runtime_sha256: b[24..56].try_into().expect("32 bytes"),
        packed: (u64_at(56), u64_at(64)),
        puyc: (u64_at(72), u64_at(80)),
    };
    for (at, n) in [header.packed, header.puyc] {
        if at < HEADER_LEN as u64 || at.checked_add(n).is_none_or(|end| end > len) {
            return Err(BROKEN);
        }
    }
    Ok(header)
}

/// The internal environment variable through which `puy-stub` tells the runtime it unpacked
/// where its program is (`docs/spec/build.md` 7.3).
pub const PAYLOAD_FROM: &str = "PUY_PAYLOAD_FROM";

/// The value of [`PAYLOAD_FROM`]: the file descriptors `puy-stub` left open, separated by commas
/// (the compressed executable open for reading, then others the runtime only closes; `-` when
/// there are none and the runtime opens `outer` itself), a colon, and the path of the compressed
/// executable.
pub fn payload_from(fds: &[i32], outer: &str) -> String {
    if fds.is_empty() {
        return format!("-:{outer}");
    }
    let fds: Vec<String> = fds.iter().map(i32::to_string).collect();
    format!("{}:{outer}", fds.join(","))
}

/// The file descriptors and the path of a value of [`PAYLOAD_FROM`]; `None` when it is not one.
pub fn parse_payload_from(value: &str) -> Option<(Vec<i32>, &str)> {
    let (fds, outer) = value.split_once(':')?;
    if outer.is_empty() {
        return None;
    }
    if fds == "-" {
        return Some((Vec::new(), outer));
    }
    let fds = fds
        .split(',')
        .map(|n| n.parse::<i32>().ok().filter(|n| *n >= 0))
        .collect::<Option<_>>()?;
    Some((fds, outer))
}

#[cfg(test)]
mod tests {
    use super::*;

    // A bundle is the documented header, the compressed runtime right after it and the `.puyc`
    // at the next multiple of 8, and its header is read back.
    #[test]
    fn bundle_round_trips() {
        let b = write(b"packed", 1000, [7; 32], b"PUYC-x");
        assert_eq!(&b[..16], b"PUYSTUB\0\x01\0\0\0\0\0\0\0");
        assert_eq!(&b[88..94], b"packed");
        assert_eq!(&b[96..102], b"PUYC-x");
        assert_eq!(b.len(), 102);
        assert_eq!(
            parse(&b, b.len() as u64),
            Ok(Header {
                runtime_len: 1000,
                runtime_sha256: [7; 32],
                packed: (88, 6),
                puyc: (96, 6),
            })
        );
    }

    // A bundle whose parts point past its end, or of another version, is refused.
    #[test]
    fn broken_bundles() {
        let b = write(b"packed", 1000, [7; 32], b"PUYC-x");
        assert_eq!(parse(&b, 101), Err("the compressed program is broken"));
        assert_eq!(
            parse(&b[..40], 102),
            Err("the compressed program is broken")
        );
        let mut other = b.clone();
        other[8] = 2;
        assert_eq!(
            parse(&other, 102),
            Err("unknown version of the compressed program")
        );
    }

    // The value of `PUY_PAYLOAD_FROM` names descriptors or `-`, then the path, which may hold
    // colons (a drive of Windows).
    #[test]
    fn payload_from_values() {
        assert_eq!(payload_from(&[3, 14], "/a/b"), "3,14:/a/b");
        assert_eq!(parse_payload_from("3,14:/a/b"), Some((vec![3, 14], "/a/b")));
        assert_eq!(
            parse_payload_from(&payload_from(&[], r"C:\a\b.exe")),
            Some((Vec::new(), r"C:\a\b.exe"))
        );
        for bad in ["", "3", "3:", "x:/a", "-1:/a", "3,:/a", ":/a"] {
            assert_eq!(parse_payload_from(bad), None, "{bad}");
        }
    }
}
