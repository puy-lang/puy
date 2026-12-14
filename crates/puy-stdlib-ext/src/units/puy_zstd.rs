//! Zstandard compression for the Pascal unit `Puy.Zstd` (`docs/spec/stdlib/Puy.Zstd/README.md`):
//! the unit `Puy.Zstd.Native`, on the crate `shiguredo_zstd`.
//!
//! The crate works on whole buffers only, so every call takes all of its input at once. The
//! decompression passes its limit to the decoder, which checks it block by block: the output never
//! grows past the limit, whatever the input declares.

#[puy_ext::pascal_module(unit = "Puy.Zstd.Native")]
pub mod native {
    use puy_ext::prelude::*;
    use shiguredo_zstd::{decoder::Decoder, dictionary::Dictionary, encoder, error::Error};

    /// The errors of `Puy.Zstd`; a dictionary that cannot be read raises it as is.
    #[pascal_exception(name = "EZstdError")]
    pub struct ZstdError;

    /// The compression failed.
    #[pascal_exception(name = "EZstdCompressionError", parent = EZstdError)]
    pub struct ZstdCompressionError;

    /// The compressed data is broken, needs another dictionary or exceeds the limit.
    #[pascal_exception(name = "EZstdDecompressionError", parent = EZstdError)]
    pub struct ZstdDecompressionError;

    /// The largest `TBytes` (docs/spec/types.md 9): the output never exceeds it.
    const MAX_BYTES: i64 = i32::MAX as i64;

    /// A dictionary, read once: its bytes (the encoder reads them again) and its parsed tables.
    #[pascal_class(name = "TZstdDictionary")]
    pub struct ZstdDictionary {
        data: Vec<u8>,
        parsed: Dictionary,
    }

    #[pascal_methods]
    impl ZstdDictionary {
        /// Reads a formatted dictionary (one that starts with the dictionary magic number) or
        /// takes any other bytes as a raw content dictionary.
        #[pascal_constructor]
        pub fn create(data: &[u8]) -> Result<Self, PasError> {
            let parsed = Dictionary::parse(data)
                .map_err(|_| ZstdError::error("invalid Zstandard dictionary"))?;
            Ok(Self { data: data.to_vec(), parsed })
        }

        /// The dictionary's ID: 0 for a raw content dictionary.
        #[pascal_function(getter = "Id")]
        pub fn get_id(&self) -> u32 {
            self.parsed.id()
        }
    }

    /// Compresses `input` into one frame that records its size and checksum.
    #[pascal_function]
    pub fn compress(
        input: &[u8],
        dictionary: Option<PasObj<ZstdDictionary>>,
    ) -> Result<Vec<u8>, PasError> {
        let packed = match dictionary {
            Some(dictionary) => encoder::encode_using_dictionary(input, &dictionary.borrow()?.data),
            None => encoder::encode(input),
        };
        let packed = packed.map_err(|e| ZstdCompressionError::error(e.to_string()))?;
        if packed.len() as u64 > MAX_BYTES as u64 {
            return Err(ZstdCompressionError::error("the compressed data is too large"));
        }
        Ok(packed)
    }

    /// Decompresses the frames of `input` (skipping skippable frames), appending at most
    /// `max_output_size` bytes (at most the largest `TBytes`; the caller checks the sign).
    #[pascal_function]
    pub fn decompress(
        input: &[u8],
        max_output_size: i64,
        dictionary: Option<PasObj<ZstdDictionary>>,
    ) -> Result<Vec<u8>, PasError> {
        if input.is_empty() {
            return Err(decompression_error(Error::UnexpectedEof));
        }
        let limit = usize::try_from(max_output_size.clamp(0, MAX_BYTES))
            .expect("a limit between 0 and i32::MAX fits a usize");
        let mut output = Vec::new();
        let mut decoder = Decoder::new();
        let result = match dictionary {
            Some(dictionary) => {
                let dictionary = dictionary.borrow()?;
                decoder.decompress_using_dictionary(
                    input,
                    &mut output,
                    limit,
                    Some(&dictionary.parsed),
                )
            }
            None => decoder.decompress(input, &mut output, limit),
        };
        result.map_err(decompression_error)?;
        Ok(output)
    }

    /// The message of each error of the decoder (docs/spec/stdlib/Puy.Zstd/README.md 3).
    fn decompression_error(e: Error) -> PasError {
        let message = match e {
            Error::UnexpectedEof | Error::EmptyInput => "unexpected end of compressed data",
            Error::BadMagicNumber | Error::BadFrameHeader => "invalid Zstandard frame header",
            Error::ChecksumMismatch => "compressed data checksum mismatch",
            Error::FrameContentSizeMismatch => "Zstandard frame content size mismatch",
            Error::WindowTooLarge => "Zstandard window size is too large",
            Error::OutputTooLarge => "decompressed data exceeds the size limit",
            Error::DictionaryMismatch => "the dictionary does not match the compressed data",
            _ => "invalid Zstandard compressed data",
        };
        ZstdDecompressionError::error(message)
    }
}
