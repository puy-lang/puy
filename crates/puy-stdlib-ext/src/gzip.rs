//! Whole-buffer gzip (RFC 1952) over the DEFLATE codec of System.ZLib, for the archives of the
//! package manager (`docs/design/packages.md` 6.4). No I/O: bytes in, bytes out.

use crate::system_zlib::codec::{self, CHUNK, Deflater, InflateError, Inflater};

/// Compresses `data` as one gzip member with a fixed header (no name, no time, OS "unknown"), so
/// that the same bytes give the same archive in every version with the same compressor.
pub fn compress(data: &[u8]) -> Vec<u8> {
    compress_with(data, 2)
}

/// Compresses `data` as [`compress`] does, at the highest level of System.ZLib (`zcMax`): for the
/// embedded files a build keeps as gzip (`docs/spec/build.md` 5.5).
pub fn compress_max(data: &[u8]) -> Vec<u8> {
    compress_with(data, 3)
}

/// Compresses `data` at `level` (0 to 3, as `TZCompressionLevel`).
fn compress_with(data: &[u8], level: u8) -> Vec<u8> {
    let mut out = vec![0x1f, 0x8b, 8, 0, 0, 0, 0, 0, 0, 255];
    Deflater::new(32 * 1024, level).write(data, true, &mut out);
    out.extend(crc32(data).to_le_bytes());
    out.extend((data.len() as u32).to_le_bytes());
    out
}

/// Decompresses one gzip member. Fails with an English reason when the data is not gzip, is
/// damaged, or would decompress to more than `limit` bytes.
pub fn decompress(data: &[u8], limit: usize) -> Result<Vec<u8>, String> {
    let bad = || "not a gzip file".to_string();
    if data.len() < 18 || data[0] != 0x1f || data[1] != 0x8b || data[2] != 8 {
        return Err(bad());
    }
    let flags = data[3];
    if flags & 0xe0 != 0 {
        return Err(bad());
    }
    let mut at = 10;
    if flags & 4 != 0 {
        let len = usize::from(u16::from_le_bytes([
            *data.get(at).ok_or_else(bad)?,
            *data.get(at + 1).ok_or_else(bad)?,
        ]));
        at += 2 + len;
    }
    // The file name and the comment end with a zero byte
    for bit in [8, 16] {
        if flags & bit != 0 {
            let end = data.get(at..).ok_or_else(bad)?.iter().position(|&b| b == 0);
            at += end.ok_or_else(bad)? + 1;
        }
    }
    if flags & 2 != 0 {
        at += 2;
    }
    let body = data.get(at..).ok_or_else(bad)?;
    let (out, offset) = inflate(body, limit)?;
    let trailer = body.get(offset..offset + 8).ok_or_else(bad)?;
    let crc = u32::from_le_bytes([trailer[0], trailer[1], trailer[2], trailer[3]]);
    let size = u32::from_le_bytes([trailer[4], trailer[5], trailer[6], trailer[7]]);
    if crc != crc32(&out) || size != out.len() as u32 {
        return Err("damaged compressed data (checksum mismatch)".to_string());
    }
    Ok(out)
}

/// Decompresses the DEFLATE data at the start of `body` (RFC 1951: that of a gzip member or of a
/// file of a ZIP archive), and says how many bytes of `body` it takes. Fails as [`decompress`] does.
pub fn inflate(body: &[u8], limit: usize) -> Result<(Vec<u8>, usize), String> {
    let mut inflater = Inflater::new(32 * 1024);
    let mut out = Vec::new();
    let mut offset = 0;
    while !inflater.is_done() {
        let output = inflater.pull(&body[offset..], CHUNK).map_err(|e| {
            match e {
                InflateError::MoreInput => "unexpected end of compressed data",
                _ => "damaged compressed data",
            }
            .to_string()
        })?;
        if output.consumed == 0 && output.bytes.is_empty() && !inflater.is_done() {
            return Err("unexpected end of compressed data".to_string());
        }
        offset += output.consumed;
        out.extend_from_slice(&output.bytes);
        if out.len() > limit {
            return Err(format!("it is larger than {limit} bytes when decompressed"));
        }
    }
    Ok((out, offset))
}

/// The CRC-32 of `data`, as gzip and ZIP keep it.
pub fn crc32(data: &[u8]) -> u32 {
    codec::crc32(0, data)
}

#[cfg(test)]
mod tests {
    use super::{compress, compress_max, decompress};

    // What `compress` writes, `decompress` reads back, for an empty buffer and for data across
    // several DEFLATE blocks.
    #[test]
    fn round_trip() {
        let long: Vec<u8> = (0..100_000u32).map(|i| (i % 251) as u8).collect();
        for data in [&b""[..], b"hello", &long] {
            for packed in [compress(data), compress_max(data)] {
                assert_eq!(
                    decompress(&packed, 1 << 20).as_deref(),
                    Ok(data),
                    "{}",
                    data.len()
                );
            }
        }
    }

    // The limit stops decompression, and damaged data fails instead of returning garbage.
    #[test]
    fn limits_and_damage() {
        let packed = compress(&[0u8; 5000]);
        assert!(decompress(&packed, 100).is_err());
        let mut bad = packed.clone();
        let n = bad.len();
        bad[n - 5] ^= 1;
        assert!(decompress(&bad, 1 << 20).is_err());
        assert_eq!(decompress(b"plain", 10), Err("not a gzip file".to_string()));
    }
}
