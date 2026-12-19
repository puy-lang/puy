//! The unpacker of the output of `puy build --target web --compress` (`docs/spec/build.md` 7.5,
//! `docs/spec/web.md` 4.7): a small module of wasm32-unknown-unknown that the glue (`puy.js`)
//! instantiates to unpack the runtime (`<name>.wasm`) and the program (`<name>.puyc`), which
//! `puy build` compressed with Zstandard, before it compiles and starts them.
//!
//! It has no imports. Its exports (the glue calls nothing else):
//!
//! - `memory`
//! - `puy_alloc(len) -> ptr`: bytes for the input of `puy_unpack`, which takes them over
//! - `puy_unpack(ptr, len, limit) -> status`: unpacks the input; [`UNPACKED`], [`BROKEN`] or
//!   [`TOO_LARGE`] (more than `limit` bytes unpacked)
//! - `puy_unpacked() -> ptr` and `puy_unpacked_len() -> len`: the bytes of the last
//!   `puy_unpack` that succeeded, until the next `puy_unpack` or `puy_release`
//! - `puy_release()`: frees them

/// `puy_unpack` unpacked the input.
pub const UNPACKED: i32 = 0;
/// The input is not Zstandard or is broken.
pub const BROKEN: i32 = 1;
/// The input unpacks to more bytes than the limit.
pub const TOO_LARGE: i32 = 2;

/// The bytes of `input` unpacked, at most `limit` of them; else the status of the failure
/// ([`BROKEN`] or [`TOO_LARGE`]).
pub fn unpack(input: &[u8], limit: usize) -> Result<Vec<u8>, i32> {
    let mut output = Vec::new();
    match shiguredo_zstd::decoder::Decoder::new().decompress(input, &mut output, limit) {
        Ok(()) if !input.is_empty() => Ok(output),
        Ok(()) => Err(BROKEN),
        Err(shiguredo_zstd::error::Error::OutputTooLarge) => Err(TOO_LARGE),
        Err(_) => Err(BROKEN),
    }
}

#[cfg(target_arch = "wasm32")]
mod exports {
    use std::sync::Mutex;

    /// The bytes of the last `puy_unpack` that succeeded.
    static UNPACKED: Mutex<Vec<u8>> = Mutex::new(Vec::new());

    fn unpacked() -> std::sync::MutexGuard<'static, Vec<u8>> {
        // Nothing panics while it is held (a panic aborts)
        UNPACKED.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Bytes for the input of [`puy_unpack`], which takes them over.
    #[unsafe(no_mangle)]
    pub extern "C" fn puy_alloc(len: usize) -> *mut u8 {
        Box::into_raw(vec![0u8; len].into_boxed_slice()).cast()
    }

    /// Unpacks the `len` bytes at `ptr`, at most `limit` bytes; the status of
    /// [`crate::unpack`]. The previous bytes unpacked are freed first.
    ///
    /// # Safety
    ///
    /// `ptr` and `len` are those of one [`puy_alloc`].
    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn puy_unpack(ptr: *mut u8, len: usize, limit: usize) -> i32 {
        // SAFETY: the bytes of one `puy_alloc`, which this call takes over
        let input = unsafe { Box::from_raw(std::ptr::slice_from_raw_parts_mut(ptr, len)) };
        *unpacked() = Vec::new();
        match crate::unpack(&input, limit) {
            Ok(bytes) => {
                drop(input);
                *unpacked() = bytes;
                crate::UNPACKED
            }
            Err(status) => status,
        }
    }

    /// Where the bytes of the last [`puy_unpack`] that succeeded are.
    #[unsafe(no_mangle)]
    pub extern "C" fn puy_unpacked() -> *const u8 {
        unpacked().as_ptr()
    }

    /// How many bytes the last [`puy_unpack`] that succeeded unpacked.
    #[unsafe(no_mangle)]
    pub extern "C" fn puy_unpacked_len() -> usize {
        unpacked().len()
    }

    /// Frees the bytes of the last [`puy_unpack`].
    #[unsafe(no_mangle)]
    pub extern "C" fn puy_release() {
        *unpacked() = Vec::new();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // What the encoder of `puy build` packs comes back whole when it fits the limit.
    #[test]
    fn unpacks_within_the_limit() {
        let packed = shiguredo_zstd::encoder::encode(b"hello, hello, hello").unwrap();
        assert_eq!(unpack(&packed, 19).unwrap(), b"hello, hello, hello");
    }

    // One byte more than the limit is refused as too large, not as broken.
    #[test]
    fn refuses_more_than_the_limit() {
        let packed = shiguredo_zstd::encoder::encode(&[0u8; 100_000]).unwrap();
        assert_eq!(unpack(&packed, 99_999), Err(TOO_LARGE));
    }

    // Bytes that are not Zstandard, and no bytes at all, are broken.
    #[test]
    fn refuses_what_is_not_zstandard() {
        assert_eq!(unpack(b"\0asm\x01\0\0\0", 1000), Err(BROKEN));
        assert_eq!(unpack(b"", 1000), Err(BROKEN));
        let packed = shiguredo_zstd::encoder::encode(b"hello, hello, hello").unwrap();
        assert_eq!(unpack(&packed[..packed.len() - 1], 1000), Err(BROKEN));
    }
}
