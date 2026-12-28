//! Writers for Puy executables and compressed payloads. Callers provide the bytes of the
//! runtime, program, and (for compressed native executables) the unpacking stub.

pub mod compress;
pub mod elf;
pub mod linked;
pub mod macho;
pub mod pe;
pub mod rsrc;
pub mod winres;

/// The native build target and the information its executable format uses.
pub struct Target<'a> {
    /// A native target of `puy build`, such as `linux-x64`, `windows-arm64`, or `macos-x64`.
    pub name: &'a str,
    /// The output file name, used as the Mach-O signature identifier.
    pub file_name: &'a str,
    /// The resources to attach for Windows targets.
    pub windows_resources: Option<&'a winres::Resources>,
}

/// Attaches `puyc` to the runtime in the executable format of `target`.
pub fn make_executable(
    target: Target<'_>,
    runtime: &[u8],
    puyc: &[u8],
) -> Result<Vec<u8>, &'static str> {
    match target.name.split_once('-').map(|(os, _)| os) {
        Some("linux") => Ok(elf::attach(runtime, puyc)),
        Some("macos") => macho::attach(runtime, puyc, target.file_name),
        Some("windows") => {
            let resources = target
                .windows_resources
                .ok_or("missing Windows resources")?;
            pe::attach(runtime, puyc, resources)
        }
        _ => Err("unsupported native executable target"),
    }
}

/// Attaches the bundle of a precompressed runtime and `puyc` to the stub in the executable
/// format of `target`. The length and SHA-256 are those of the runtime before compression.
pub fn make_compressed_executable(
    target: Target<'_>,
    stub: &[u8],
    packed: &[u8],
    runtime_len: u64,
    runtime_sha256: [u8; 32],
    puyc: &[u8],
) -> Result<Vec<u8>, &'static str> {
    let bundle = puy_host::payload::bundle::write(packed, runtime_len, runtime_sha256, puyc);
    make_executable(target, stub, &bundle)
}

fn sha256(bytes: &[u8]) -> [u8; 32] {
    ring::digest::digest(&ring::digest::SHA256, bytes)
        .as_ref()
        .try_into()
        .expect("SHA-256 has 32 bytes")
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use puy_host::payload::{bundle, read_attached};

    use super::{Target, make_compressed_executable};

    // The bundle keeps the caller's compressed bytes, length, and digest.
    #[test]
    fn compressed_executable_uses_prepacked_runtime() {
        // A single Zstandard raw block containing `abc`.
        let packed = b"\x28\xb5\x2f\xfd\x20\x03\x19\x00\x00abc";
        let executable = make_compressed_executable(
            Target {
                name: "linux-x64",
                file_name: "hello",
                windows_resources: None,
            },
            b"stub",
            packed,
            3,
            [7; 32],
            b"PUYC",
        )
        .unwrap();
        let attached = read_attached(&mut Cursor::new(executable))
            .unwrap()
            .unwrap();
        assert_eq!(
            bundle::parse(&attached, attached.len() as u64),
            Ok(bundle::Header {
                runtime_len: 3,
                runtime_sha256: [7; 32],
                packed: (88, 12),
                puyc: (104, 4),
            })
        );
        assert_eq!(&attached[88..100], packed);
        assert_eq!(&attached[104..], b"PUYC");
    }
}
