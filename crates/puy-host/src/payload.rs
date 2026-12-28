//! The program attached to an executable `puy build` makes (`docs/spec/build.md` 2.5): the form
//! of the footer of ELF, shared by its writer (`puy build`) and its reader (the runtime).
//!
//! The `.puyc` is placed after the runtime at an offset aligned to 8 bytes, and the file ends with
//! a footer of 32 bytes (little-endian): the magic `PUYPAYLD`, the offset of the `.puyc` (u64),
//! its length (u64), the footer's version (u32) and a reserved u32 (0). The executables of
//! Windows and macOS hold the program in a section instead (`pe`, `macho`).

pub mod bundle;
pub mod macho;
pub mod parts;
pub mod pe;

use std::io::{Read, Seek, SeekFrom};

/// The first 8 bytes of the footer.
pub const MAGIC: &[u8; 8] = b"PUYPAYLD";

/// The length of the footer.
pub const FOOTER_LEN: u64 = 32;

/// The version of the footer this runtime writes and reads.
pub const FOOTER_VERSION: u32 = 1;

/// The alignment of the attached `.puyc`.
const ALIGN: usize = 8;

/// Attaches `puyc` to `runtime` (the bytes of the runtime's executable): the bytes of the
/// executable with the program.
pub fn attach(runtime: &[u8], puyc: &[u8]) -> Vec<u8> {
    let start = runtime.len().next_multiple_of(ALIGN);
    let mut out = Vec::with_capacity(start + puyc.len() + FOOTER_LEN as usize);
    out.extend_from_slice(runtime);
    out.resize(start, 0);
    out.extend_from_slice(puyc);
    out.extend_from_slice(&footer(start as u64, puyc.len() as u64));
    out
}

/// The footer of a `.puyc` of `len` bytes at `start`.
fn footer(start: u64, len: u64) -> [u8; FOOTER_LEN as usize] {
    let mut f = [0u8; FOOTER_LEN as usize];
    f[..8].copy_from_slice(MAGIC);
    f[8..16].copy_from_slice(&start.to_le_bytes());
    f[16..24].copy_from_slice(&len.to_le_bytes());
    f[24..28].copy_from_slice(&FOOTER_VERSION.to_le_bytes());
    f
}

/// Where the `.puyc` is, read from the last `FOOTER_LEN` bytes of a file of `size` bytes:
/// `Ok(None)` without the magic (no program attached), `Err` with a reason when the footer is
/// not one this runtime reads.
pub fn locate(footer: &[u8], size: u64) -> Result<Option<(u64, u64)>, &'static str> {
    if footer.len() as u64 != FOOTER_LEN || &footer[..8] != MAGIC {
        return Ok(None);
    }
    let word = |at: usize| u64::from_le_bytes(footer[at..at + 8].try_into().expect("8 bytes"));
    let version = u32::from_le_bytes(footer[24..28].try_into().expect("4 bytes"));
    if version != FOOTER_VERSION {
        return Err("unknown version of the footer");
    }
    let (start, len) = (word(8), word(16));
    // The program ends where the footer starts, inside a file at least as long as the footer
    match (start.checked_add(len), size.checked_sub(FOOTER_LEN)) {
        (Some(end), Some(limit)) if end <= limit => Ok(Some((start, len))),
        _ => Err("the footer points outside the file"),
    }
}

/// Where the `.puyc` attached to the ELF file `file` is and its length (`Ok(None)` when none
/// is), or the reason it cannot be read.
pub fn locate_in_file<F: Read + Seek>(file: &mut F) -> Result<Option<(u64, u64)>, String> {
    let size = file.seek(SeekFrom::End(0)).map_err(|e| e.to_string())?;
    if size < FOOTER_LEN {
        return Ok(None);
    }
    let mut footer = [0u8; FOOTER_LEN as usize];
    file.seek(SeekFrom::Start(size - FOOTER_LEN))
        .and_then(|_| file.read_exact(&mut footer))
        .map_err(|e| e.to_string())?;
    Ok(locate(&footer, size)?)
}

/// The `len` bytes of `file` at `start`, or the reason they cannot be read.
pub fn read_range<F: Read + Seek>(file: &mut F, start: u64, len: u64) -> Result<Vec<u8>, String> {
    let mut bytes = vec![0u8; usize::try_from(len).map_err(|_| "the program is too large")?];
    file.seek(SeekFrom::Start(start))
        .and_then(|_| file.read_exact(&mut bytes))
        .map_err(|e| e.to_string())?;
    Ok(bytes)
}

/// The `.puyc` attached to the ELF file `file` (`Ok(None)` when none is), or the reason it cannot
/// be read.
pub fn read_attached<F: Read + Seek>(file: &mut F) -> Result<Option<Vec<u8>>, String> {
    match locate_in_file(file)? {
        Some((start, len)) => read_range(file, start, len).map(Some),
        None => Ok(None),
    }
}

/// Where the program attached to the executable `file` of this computer's format is and its
/// length (`Ok(None)` when none is): the section `.puy` on Windows, the section
/// `__PUY,__payload` on macOS, the footer elsewhere. For the runtime a compressed executable
/// unpacks, which reads the program from the file of the compressed executable
/// (`docs/spec/build.md` 7.3).
pub fn locate_attached<F: Read + Seek>(file: &mut F) -> Result<Option<(u64, u64)>, String> {
    if cfg!(windows) {
        pe::locate_in_file(file)
    } else if cfg!(target_os = "macos") {
        macho::locate_in_file(file)
    } else {
        locate_in_file(file)
    }
}

/// The first `len` bytes of `file` (fewer when it is shorter). `len` comes from the headers of
/// the file, which may be broken: the buffer grows with what is read, not with `len`.
fn read_head<F: Read + Seek>(file: &mut F, len: usize) -> Result<Vec<u8>, String> {
    let mut head = Vec::new();
    file.seek(SeekFrom::Start(0))
        .and_then(|_| file.take(len as u64).read_to_end(&mut head))
        .map_err(|e| e.to_string())?;
    Ok(head)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    // The attached program is found again after a runtime of any length, at an offset aligned
    // to 8 bytes, and the footer is the documented 32 bytes.
    #[test]
    fn attached_program_round_trips() {
        for runtime_len in [0usize, 1, 7, 8, 13] {
            let runtime = vec![0xAAu8; runtime_len];
            let exe = attach(&runtime, b"PUYC-program");
            let start = runtime_len.next_multiple_of(8);
            assert_eq!(&exe[start..start + 12], b"PUYC-program", "{runtime_len}");
            assert_eq!(
                &exe[exe.len() - 32..],
                &[
                    b'P',
                    b'U',
                    b'Y',
                    b'P',
                    b'A',
                    b'Y',
                    b'L',
                    b'D', //
                    start as u8,
                    0,
                    0,
                    0,
                    0,
                    0,
                    0,
                    0, //
                    12,
                    0,
                    0,
                    0,
                    0,
                    0,
                    0,
                    0, //
                    1,
                    0,
                    0,
                    0,
                    0,
                    0,
                    0,
                    0,
                ],
                "{runtime_len}"
            );
            let back = read_attached(&mut Cursor::new(exe)).unwrap();
            assert_eq!(back.as_deref(), Some(&b"PUYC-program"[..]), "{runtime_len}");
        }
    }

    // A footer read as if from a file shorter than itself points outside it (no overflow).
    #[test]
    fn footer_of_a_short_file() {
        let exe = attach(&[], b"");
        assert_eq!(
            locate(&exe[exe.len() - 32..], 31),
            Err("the footer points outside the file")
        );
    }

    // A file without the magic at its end has no program attached; a footer with the magic
    // that points outside the file or has another version is refused.
    #[test]
    fn footers_without_a_program() {
        let plain = vec![0u8; 100];
        assert_eq!(read_attached(&mut Cursor::new(plain)).unwrap(), None);
        assert_eq!(read_attached(&mut Cursor::new(b"short")).unwrap(), None);
        let mut outside = attach(&[0; 8], b"x");
        // The length of the program: 256 bytes
        let at = outside.len() - 16;
        outside[at..at + 8].copy_from_slice(&[0, 1, 0, 0, 0, 0, 0, 0]);
        assert_eq!(
            read_attached(&mut Cursor::new(&outside)).unwrap_err(),
            "the footer points outside the file"
        );
        let mut version = attach(&[0; 8], b"x");
        let at = version.len() - 8;
        version[at] = 2;
        assert_eq!(
            read_attached(&mut Cursor::new(&version)).unwrap_err(),
            "unknown version of the footer"
        );
    }
}
