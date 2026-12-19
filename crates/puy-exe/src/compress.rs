//! Compression for `puy build --compress` (`docs/spec/build.md` 7).

use puy_host::payload::bundle::write;

/// `bytes` compressed with Zstandard (`docs/spec/build.md` 7.2, 7.5), or why they cannot be.
pub fn pack(bytes: &[u8]) -> Result<Vec<u8>, String> {
    shiguredo_zstd::encoder::encode(bytes).map_err(|e| format!("{e:?}"))
}

/// The parts of the bundle derived from the runtime.
pub struct PackedRuntime {
    pub bytes: Vec<u8>,
    pub runtime_len: u64,
    pub runtime_sha256: [u8; 32],
}

/// Compresses the runtime and records the length and SHA-256 that the stub verifies after
/// unpacking.
pub fn pack_runtime(runtime: &[u8]) -> Result<PackedRuntime, String> {
    Ok(PackedRuntime {
        bytes: pack(runtime)?,
        runtime_len: runtime.len() as u64,
        runtime_sha256: super::sha256(runtime),
    })
}

/// Builds a bundle from the uncompressed `runtime` and `puyc`, or reports why the runtime
/// could not be compressed.
pub fn bundle(runtime: &[u8], puyc: &[u8]) -> Result<Vec<u8>, String> {
    let packed = pack_runtime(runtime)?;
    Ok(write(
        &packed.bytes,
        packed.runtime_len,
        packed.runtime_sha256,
        puyc,
    ))
}

#[cfg(test)]
mod tests {
    // The raw-runtime entry point compresses the runtime and records its original length and hash.
    #[test]
    fn bundle_packs_raw_runtime() {
        let bundle = super::bundle(b"abc", b"PUYC").unwrap();
        let header = puy_host::payload::bundle::parse(&bundle, bundle.len() as u64).unwrap();
        assert_eq!(header.runtime_len, 3);
        assert_eq!(
            puy_host::hex(&header.runtime_sha256),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        let (start, len) = header.packed;
        let packed = &bundle[start as usize..(start + len) as usize];
        assert_eq!(shiguredo_zstd::decoder::decode(packed).unwrap(), b"abc");
        assert_eq!(&bundle[header.puyc.0 as usize..], b"PUYC");
    }
}
