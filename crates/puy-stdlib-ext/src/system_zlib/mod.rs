//! The DEFLATE bit stream (RFC 1951), separate from its zlib and gzip wrappers.

mod deflate;
mod huffman;
mod inflate;

pub(crate) use deflate::Deflater;
pub(crate) use huffman::code_lengths;
pub(crate) use inflate::{InflateError, Inflater};

pub(crate) const CHUNK: usize = 32 * 1024;
const MAX_MATCH: usize = 258;

const LENGTH_BASES: [u16; 29] = [
    3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131,
    163, 195, 227, 258,
];
const LENGTH_EXTRA: [u8; 29] =
    [0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0];
const DISTANCE_BASES: [u16; 30] = [
    1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537,
    2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
];
const DISTANCE_EXTRA: [u8; 30] = [
    0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13,
    13,
];
/// The order in which a dynamic block stores the lengths of the code length code.
const CODE_LENGTH_ORDER: [usize; 19] =
    [16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15];

pub(super) fn adler32(checksum: u32, data: &[u8]) -> u32 {
    let mut a = checksum & 0xffff;
    let mut b = checksum >> 16;
    // This batch size keeps both sums within u32 before reducing them.
    for chunk in data.chunks(5552) {
        for &byte in chunk {
            a += u32::from(byte);
            b += a;
        }
        a %= 65521;
        b %= 65521;
    }
    (b << 16) | a
}

/// The entry `b` of the table `k` is the CRC of the byte `b` followed by `k` zero bytes.
const fn crc_tables() -> [[u32; 256]; 8] {
    let mut tables = [[0; 256]; 8];
    let mut byte = 0;
    while byte < 256 {
        let mut crc = byte as u32;
        let mut bit = 0;
        while bit < 8 {
            crc = (crc >> 1) ^ if crc & 1 == 0 { 0 } else { 0xedb88320 };
            bit += 1;
        }
        tables[0][byte] = crc;
        byte += 1;
    }
    let mut zeros = 1;
    while zeros < tables.len() {
        let mut byte = 0;
        while byte < 256 {
            let shorter = tables[zeros - 1][byte];
            tables[zeros][byte] = (shorter >> 8) ^ tables[0][(shorter & 0xff) as usize];
            byte += 1;
        }
        zeros += 1;
    }
    tables
}

/// Continues `checksum` (0 at the start) with `data`, 8 bytes at a time: the CRC of a block is the
/// XOR of the CRCs of its bytes, each followed by as many zero bytes as come after it.
pub(crate) fn crc32(checksum: u32, data: &[u8]) -> u32 {
    static TABLES: [[u32; 256]; 8] = crc_tables();
    let mut crc = !checksum;
    let (blocks, rest) = data.as_chunks::<8>();
    for block in blocks {
        // The CRC so far goes into the first 4 bytes of the block.
        let mixed = (u64::from_le_bytes(*block) ^ u64::from(crc)).to_le_bytes();
        crc = 0;
        for (byte, table) in mixed.into_iter().zip(TABLES.iter().rev()) {
            crc ^= table[usize::from(byte)];
        }
    }
    for &byte in rest {
        crc = (crc >> 8) ^ TABLES[0][usize::from(crc as u8 ^ byte)];
    }
    !crc
}

#[cfg(test)]
mod tests {
    use super::crc32;

    // The published check value of CRC-32, in one call and continued after each byte.
    #[test]
    fn crc32_check_value() {
        let data = b"123456789";
        for split in 0..=data.len() {
            let (head, tail) = data.split_at(split);
            assert_eq!(crc32(crc32(0, head), tail), 0xcbf43926, "{split}");
        }
    }

    // Lengths around the blocks of 8 bytes, in one call and continued from every position. The
    // values are those of zlib.crc32 in Python.
    #[test]
    fn crc32_of_short_inputs() {
        let data: Vec<u8> = (0..40u32).map(|i| (i * 151 + 7) as u8).collect();
        #[rustfmt::skip]
        let expected: [u32; 41] = [
            0x00000000, 0x4c667a2e, 0x192f3a7b, 0x437fac20, 0x7bfd3e72, 0xb8c93241, 0x8e094cbb,
            0x09372f17, 0x646df59f, 0xe908a2b0, 0x9b82a062, 0xaf9ef39c, 0xc1c1e928, 0x6d134f72,
            0x490b3e72, 0x63400d97, 0x1c004b1f, 0x917706ac, 0xea4b5a4f, 0x9237afb1, 0x419927bf,
            0x96475bd9, 0x80fc4ae0, 0x058fc129, 0x6e61e356, 0xfbb547f6, 0xf4206a66, 0x63fd26c3,
            0x6adcb7a4, 0x79b90e63, 0xd3a02785, 0xfdbe332d, 0xfc4b5c3f, 0x5af6fe37, 0xdd58e047,
            0x57ba87b5, 0xb63efdca, 0x46d0eaf4, 0x0e9232a8, 0x2d0317cf, 0xd72fbb89,
        ];
        for (length, expected) in expected.into_iter().enumerate() {
            for split in 0..=length {
                let checksum = crc32(crc32(0, &data[..split]), &data[split..length]);
                assert_eq!(checksum, expected, "{length} bytes, split at {split}");
            }
        }
    }
}
