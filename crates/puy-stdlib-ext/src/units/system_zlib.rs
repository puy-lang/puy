//! Bounded DEFLATE operations for the Pascal streams in System.ZLib.

#[path = "../system_zlib/mod.rs"]
pub(crate) mod codec;

#[puy_ext::pascal_module(unit = "System.ZLib.Native")]
pub mod native {
    use super::codec::{self, CHUNK, Deflater, InflateError, Inflater};
    use puy_ext::prelude::*;

    fn window_size(bits: u8) -> Result<usize, PasError> {
        if (8..=15).contains(&bits) {
            Ok(1 << bits)
        } else {
            Err(PasError::argument("invalid WindowBits"))
        }
    }

    fn range(input: &[u8], offset: u32, count: u32) -> Result<&[u8], PasError> {
        let offset = offset as usize;
        input
            .get(offset..)
            .and_then(|remaining| remaining.get(..count as usize))
            .ok_or_else(|| PasError::argument("invalid compression buffer range"))
    }

    #[pascal_function]
    pub fn update_adler32(
        checksum: u32,
        input: &[u8],
        offset: u32,
        count: u32,
    ) -> Result<u32, PasError> {
        if checksum & 0xffff >= 65521 || checksum >> 16 >= 65521 {
            return Err(PasError::argument("invalid Adler-32 state"));
        }
        Ok(codec::adler32(checksum, range(input, offset, count)?))
    }

    #[pascal_function]
    pub fn update_crc32(
        checksum: u32,
        input: &[u8],
        offset: u32,
        count: u32,
    ) -> Result<u32, PasError> {
        Ok(codec::crc32(checksum, range(input, offset, count)?))
    }

    #[pascal_class(name = "TDeflateEncoder")]
    pub struct Encoder {
        state: Deflater,
    }

    #[pascal_methods]
    impl Encoder {
        #[pascal_constructor]
        pub fn new(window_bits: u8, level: u8) -> Result<Self, PasError> {
            if level > 3 {
                return Err(PasError::argument("invalid compression level"));
            }
            Ok(Self { state: Deflater::new(window_size(window_bits)?, level) })
        }

        pub fn encode_block(
            &mut self,
            input: &[u8],
            count: u32,
            final_block: bool,
        ) -> Result<Vec<u8>, PasError> {
            if count as usize > CHUNK {
                return Err(PasError::argument("DEFLATE block exceeds the input chunk"));
            }
            let mut output = Vec::new();
            self.state.write(range(input, 0, count)?, final_block, &mut output);
            Ok(output)
        }
    }

    #[pascal_record(name = "TInflateChunk")]
    pub struct InflateChunk {
        pub consumed: i32,
        pub data: Vec<u8>,
        pub finished: bool,
        pub failure: String,
    }

    #[pascal_class(name = "TDeflateDecoder")]
    pub struct Decoder {
        state: Inflater,
    }

    #[pascal_methods]
    impl Decoder {
        #[pascal_constructor]
        pub fn new(window_bits: u8) -> Result<Self, PasError> {
            Ok(Self { state: Inflater::new(window_size(window_bits)?) })
        }

        pub fn decode_chunk(
            &mut self,
            input: &[u8],
            offset: u32,
            count: u32,
            limit: u32,
        ) -> Result<InflateChunk, PasError> {
            if count as usize > CHUNK || limit as usize > CHUNK {
                return Err(PasError::argument("DEFLATE chunk is too large"));
            }
            let input = range(input, offset, count)?;
            let output = match self.state.pull(input, limit as usize) {
                Ok(mut output) => {
                    if self.state.is_done() {
                        // ZDecompress returns this very memory when it is all of the data, and
                        // a program may keep many small results.
                        output.bytes.shrink_to_fit();
                    }
                    InflateChunk {
                        consumed: output.consumed as i32,
                        data: output.bytes,
                        finished: self.state.is_done(),
                        failure: String::new(),
                    }
                }
                Err(error) => InflateChunk {
                    consumed: 0,
                    data: Vec::new(),
                    finished: false,
                    failure: match error {
                        InflateError::MoreInput => "unexpected end of compressed data",
                        InflateError::BlockType => "invalid DEFLATE block type",
                        InflateError::StoredLength => "invalid DEFLATE stored block length",
                        InflateError::Huffman => "invalid DEFLATE Huffman code",
                        InflateError::Distance => "DEFLATE distance is outside the window",
                    }
                    .into(),
                },
            };
            Ok(output)
        }
    }
}
