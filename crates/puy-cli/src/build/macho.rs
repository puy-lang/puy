//! The executables of macOS (64-bit Mach-O; `docs/spec/build.md` 4): the runtime with the
//! `.puyc` in its reserved section `__PUY,__payload`, grown as the program needs, `__LINKEDIT`
//! moved after it, and an ad-hoc code signature made again over the new file.

use crate::runtime::payload::macho::{
    HEADER_LEN, Headers, PAGE, is_empty, payload_section, u32_at,
};

const LINKEDIT: [u8; 16] = *b"__LINKEDIT\0\0\0\0\0\0";

/// Load commands with file offsets into `__LINKEDIT`, and where those offsets are in them.
mod lc {
    pub const SYMTAB: u32 = 0x2;
    pub const DYSYMTAB: u32 = 0xB;
    pub const TWOLEVEL_HINTS: u32 = 0x16;
    pub const CODE_SIGNATURE: u32 = 0x1D;
    pub const SEGMENT_SPLIT_INFO: u32 = 0x1E;
    pub const DYLD_INFO: u32 = 0x22;
    pub const DYLD_INFO_ONLY: u32 = 0x8000_0022;
    pub const FUNCTION_STARTS: u32 = 0x26;
    pub const DATA_IN_CODE: u32 = 0x29;
    pub const DYLIB_CODE_SIGN_DRS: u32 = 0x2B;
    pub const LINKER_OPTIMIZATION_HINT: u32 = 0x2E;
    pub const ATOM_INFO: u32 = 0x36;
    pub const DYLD_EXPORTS_TRIE: u32 = 0x8000_0033;
    pub const DYLD_CHAINED_FIXUPS: u32 = 0x8000_0034;

    /// The offsets in the command `cmd` of its 32-bit file offsets.
    pub fn file_offsets(cmd: u32) -> &'static [usize] {
        match cmd {
            SYMTAB => &[8, 16],
            DYSYMTAB => &[32, 40, 48, 56, 64, 72],
            TWOLEVEL_HINTS => &[8],
            DYLD_INFO | DYLD_INFO_ONLY => &[8, 16, 24, 32, 40],
            SEGMENT_SPLIT_INFO
            | FUNCTION_STARTS
            | DATA_IN_CODE
            | DYLIB_CODE_SIGN_DRS
            | LINKER_OPTIMIZATION_HINT
            | ATOM_INFO
            | DYLD_EXPORTS_TRIE
            | DYLD_CHAINED_FIXUPS => &[8],
            _ => &[],
        }
    }
}

/// The executable made of `runtime` (the bytes of a 64-bit Mach-O runtime) with `puyc`, signed
/// ad hoc with the identifier `identifier`, or why it cannot be made of that runtime.
pub fn attach(runtime: &[u8], puyc: &[u8], identifier: &str) -> Result<Vec<u8>, &'static str> {
    const TOO_LARGE: &str = "the executable would be larger than 4 GiB";
    let h = Headers::parse(runtime)?;
    let (segment, section) =
        payload_section(&h).ok_or("it has no section for the program (`__PUY,__payload`)")?;
    let linkedit = h
        .segment(&LINKEDIT)
        .ok_or("it has no segment `__LINKEDIT`")?;
    // Only the segment right before `__LINKEDIT`, in the file and in memory, can grow: the
    // segments before it hold code and data at fixed addresses
    let start = u64::from(section.offset);
    if segment.sections.len() != 1
        || segment.fileoff.checked_add(segment.filesize) != Some(linkedit.fileoff)
        || segment.vmaddr.checked_add(segment.vmsize) != Some(linkedit.vmaddr)
        || start != segment.fileoff
        || section.size > segment.filesize
    {
        return Err("its segment for the program is not right before `__LINKEDIT`");
    }
    let start = start as usize;
    let reserved = runtime
        .get(start..start + section.size as usize)
        .ok_or("its section for the program is outside the file")?;
    if !is_empty(reserved) {
        return Err("it already has a program attached");
    }
    // A command too short for the offsets it is moved by (or for the code signature it holds)
    // would have the fields of the next one moved instead
    let too_short = |c: &&crate::runtime::payload::macho::Command| {
        let needed = match c.cmd {
            lc::CODE_SIGNATURE => 16,
            cmd => lc::file_offsets(cmd).iter().max().map_or(0, |f| f + 4),
        };
        c.size < needed
    };
    if h.commands.iter().any(|c| too_short(&c)) {
        return Err("its load commands cannot be read");
    }
    // `__LINKEDIT` without the code signature, which is made again at its end
    let signature = h.command(lc::CODE_SIGNATURE);
    let linkedit_start = linkedit.fileoff as usize;
    let linkedit_end = match signature {
        Some(c) => {
            let at = u32_at(runtime, c.at + 8).unwrap_or(0) as usize;
            let len = u32_at(runtime, c.at + 12).unwrap_or(0) as usize;
            if at + len != runtime.len() || at < linkedit_start {
                return Err("its code signature is not at its end");
            }
            at
        }
        None => runtime.len(),
    };
    if linkedit_start > linkedit_end {
        return Err("its segment `__LINKEDIT` is outside the file");
    }

    // The segment grows by whole pages, and everything in `__LINKEDIT` moves by as many
    let needed = (puyc.len() as u64).max(segment.filesize);
    let delta = (needed - segment.filesize).next_multiple_of(PAGE);
    let delta32 = u32::try_from(delta).map_err(|_| TOO_LARGE)?;
    let mut out = Vec::with_capacity(runtime.len() + delta as usize + puyc.len());
    out.extend_from_slice(&runtime[..start]);
    out.extend_from_slice(puyc);
    out.resize((segment.fileoff + segment.filesize + delta) as usize, 0);
    out.extend_from_slice(&runtime[linkedit_start..linkedit_end]);

    put_u64(&mut out, segment.at + 32, segment.vmsize + delta);
    put_u64(&mut out, segment.at + 48, segment.filesize + delta);
    put_u64(&mut out, section.at + 40, puyc.len() as u64);
    let linkedit_fileoff = linkedit.fileoff + delta;
    put_u64(&mut out, linkedit.at + 24, linkedit.vmaddr + delta);
    put_u64(&mut out, linkedit.at + 40, linkedit_fileoff);
    for c in &h.commands {
        for field in lc::file_offsets(c.cmd) {
            let value = u32_at(&out, c.at + field).expect("inside the load command");
            if value != 0 {
                let moved = value.checked_add(delta32).ok_or(TOO_LARGE)?;
                put_u32(&mut out, c.at + field, moved);
            }
        }
    }
    let signature_at = match signature {
        Some(c) => c.at,
        None => add_signature_command(&mut out, &h)?,
    };

    let code_limit = out.len().next_multiple_of(16);
    let len = signature_len(identifier, code_limit);
    let file_len = u32::try_from(code_limit + len).map_err(|_| TOO_LARGE)?;
    out.resize(code_limit, 0);
    put_u32(&mut out, signature_at + 8, code_limit as u32);
    put_u32(&mut out, signature_at + 12, len as u32);
    let linkedit_len = u64::from(file_len) - linkedit_fileoff;
    put_u64(&mut out, linkedit.at + 48, linkedit_len);
    put_u64(
        &mut out,
        linkedit.at + 32,
        linkedit_len.next_multiple_of(PAGE),
    );
    // The segment of the code: the one that maps the headers
    let text = h
        .segments
        .iter()
        .find(|s| s.fileoff == 0 && s.filesize != 0)
        .ok_or("it has no segment that maps its headers")?;
    let signature = sign(&out, identifier, text.filesize);
    debug_assert_eq!(signature.len(), len);
    out.extend_from_slice(&signature);
    Ok(out)
}

/// Adds the load command of the code signature after the others, in the zeros before the first
/// section's data: where it is.
fn add_signature_command(out: &mut [u8], h: &Headers) -> Result<usize, &'static str> {
    const NO_ROOM: &str = "it has no code signature and no room to add one";
    let at = HEADER_LEN + h.sizeofcmds;
    let first_data = h
        .segments
        .iter()
        .flat_map(|s| &s.sections)
        .map(|s| s.offset as usize)
        .filter(|o| *o != 0)
        .min()
        .unwrap_or(usize::MAX);
    if at + 16 > first_data
        || out
            .get(at..at + 16)
            .is_none_or(|b| b.iter().any(|x| *x != 0))
    {
        return Err(NO_ROOM);
    }
    put_u32(out, at, lc::CODE_SIGNATURE);
    put_u32(out, at + 4, 16);
    put_u32(out, 16, (h.ncmds + 1) as u32);
    put_u32(out, 20, (h.sizeofcmds + 16) as u32);
    Ok(at)
}

fn put_u32(out: &mut [u8], at: usize, value: u32) {
    out[at..at + 4].copy_from_slice(&value.to_le_bytes());
}

fn put_u64(out: &mut [u8], at: usize, value: u64) {
    out[at..at + 8].copy_from_slice(&value.to_le_bytes());
}

/// The blobs of the code signature (big-endian, as the published format of code signing).
mod cs {
    pub const EMBEDDED_SIGNATURE: u32 = 0xFADE_0CC0;
    pub const CODE_DIRECTORY: u32 = 0xFADE_0C02;
    /// The slots of the blobs in the index of the signature.
    pub const SLOT_CODE_DIRECTORY: u32 = 0;
    pub const SLOT_REQUIREMENTS: u32 = 2;
    pub const SLOT_SIGNATURE: u32 = 0x10000;
    /// The version of the code directory with the fields of the executable segment.
    pub const VERSION: u32 = 0x20400;
    /// Signed ad hoc: no certificate.
    pub const ADHOC: u32 = 0x2;
    /// The executable segment is that of a main executable.
    pub const EXECSEG_MAIN_BINARY: u64 = 0x1;
    pub const HASH_SHA256: u8 = 2;
    pub const HASH_LEN: usize = 32;
    /// The pages hashed are of 4 KiB (2^12).
    pub const PAGE_SHIFT: u8 = 12;
    pub const PAGE: usize = 1 << PAGE_SHIFT;
    /// The hashes before the code: the information list (-1, none) and the requirements (-2).
    pub const SPECIAL_SLOTS: usize = 2;
    /// The fixed part of a code directory of `VERSION`.
    pub const DIRECTORY_HEADER_LEN: usize = 88;
    /// The header of the signature and its index of three blobs.
    pub const SUPERBLOB_LEN: usize = 12 + 3 * 8;
    /// An empty set of requirements: the magic `0xFADE0C01`, the length, no requirement.
    pub const EMPTY_REQUIREMENTS: [u8; 12] = [0xFA, 0xDE, 0x0C, 0x01, 0, 0, 0, 12, 0, 0, 0, 0];
    /// An empty wrapper of the signature (no certificate): the magic `0xFADE0B01`, the length.
    pub const EMPTY_WRAPPER: [u8; 8] = [0xFA, 0xDE, 0x0B, 0x01, 0, 0, 0, 8];
}

/// The length of the code directory of `code_limit` bytes signed as `identifier`.
fn directory_len(identifier: &str, code_limit: usize) -> usize {
    let pages = code_limit.div_ceil(cs::PAGE);
    cs::DIRECTORY_HEADER_LEN + identifier.len() + 1 + (cs::SPECIAL_SLOTS + pages) * cs::HASH_LEN
}

/// The length of the signature of `code_limit` bytes signed as `identifier`.
fn signature_len(identifier: &str, code_limit: usize) -> usize {
    cs::SUPERBLOB_LEN
        + directory_len(identifier, code_limit)
        + cs::EMPTY_REQUIREMENTS.len()
        + cs::EMPTY_WRAPPER.len()
}

fn sha256(b: &[u8]) -> [u8; 32] {
    ring::digest::digest(&ring::digest::SHA256, b)
        .as_ref()
        .try_into()
        .expect("SHA-256 has 32 bytes")
}

/// The ad-hoc signature of `code` (the whole file before the signature) as `identifier`: a code
/// directory with the SHA-256 of each page, an empty set of requirements and an empty wrapper of
/// the signature. The executable segment is the first `exec_limit` bytes.
fn sign(code: &[u8], identifier: &str, exec_limit: u64) -> Vec<u8> {
    let be32 = |v: u32| v.to_be_bytes();
    let pages = code.len().div_ceil(cs::PAGE);
    let len = directory_len(identifier, code.len());
    let ident_at = cs::DIRECTORY_HEADER_LEN;
    let hash_at = ident_at + identifier.len() + 1 + cs::SPECIAL_SLOTS * cs::HASH_LEN;
    let mut d = Vec::with_capacity(len);
    d.extend_from_slice(&be32(cs::CODE_DIRECTORY));
    d.extend_from_slice(&be32(len as u32));
    d.extend_from_slice(&be32(cs::VERSION));
    d.extend_from_slice(&be32(cs::ADHOC));
    d.extend_from_slice(&be32(hash_at as u32));
    d.extend_from_slice(&be32(ident_at as u32));
    d.extend_from_slice(&be32(cs::SPECIAL_SLOTS as u32));
    d.extend_from_slice(&be32(pages as u32));
    d.extend_from_slice(&be32(code.len() as u32));
    // The size and type of the hashes, the platform (none) and the size of the pages
    d.extend_from_slice(&[cs::HASH_LEN as u8, cs::HASH_SHA256, 0, cs::PAGE_SHIFT]);
    // A spare word, no scatter, no team, a spare word and no 64-bit limit of the code
    d.extend_from_slice(&[0; 4 * 4 + 8]);
    d.extend_from_slice(&0u64.to_be_bytes());
    d.extend_from_slice(&exec_limit.to_be_bytes());
    d.extend_from_slice(&cs::EXECSEG_MAIN_BINARY.to_be_bytes());
    debug_assert_eq!(d.len(), cs::DIRECTORY_HEADER_LEN);
    d.extend_from_slice(identifier.as_bytes());
    d.push(0);
    // The special slots, from -2 (the requirements) to -1 (no information list)
    d.extend_from_slice(&sha256(&cs::EMPTY_REQUIREMENTS));
    d.extend_from_slice(&[0; cs::HASH_LEN]);
    for page in code.chunks(cs::PAGE) {
        d.extend_from_slice(&sha256(page));
    }
    debug_assert_eq!(d.len(), len);

    let total = signature_len(identifier, code.len());
    let mut s = Vec::with_capacity(total);
    s.extend_from_slice(&be32(cs::EMBEDDED_SIGNATURE));
    s.extend_from_slice(&be32(total as u32));
    s.extend_from_slice(&be32(3));
    let mut at = cs::SUPERBLOB_LEN;
    for (slot, blob_len) in [
        (cs::SLOT_CODE_DIRECTORY, d.len()),
        (cs::SLOT_REQUIREMENTS, cs::EMPTY_REQUIREMENTS.len()),
        (cs::SLOT_SIGNATURE, cs::EMPTY_WRAPPER.len()),
    ] {
        s.extend_from_slice(&be32(slot));
        s.extend_from_slice(&be32(at as u32));
        at += blob_len;
    }
    s.extend_from_slice(&d);
    s.extend_from_slice(&cs::EMPTY_REQUIREMENTS);
    s.extend_from_slice(&cs::EMPTY_WRAPPER);
    s
}

/// The `.puyc` in the section `__PUY,__payload` of the executable file `b` (for the tests).
#[cfg(test)]
fn attached_in_file(b: &[u8]) -> Option<&[u8]> {
    let h = Headers::parse(b).ok()?;
    let (_, s) = payload_section(&h)?;
    let start = s.offset as usize;
    let contents = b.get(start..start + s.size as usize)?;
    (!is_empty(contents)).then_some(contents)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runtime::payload::macho::{
        LC_SEGMENT_64, MH_EXECUTE, MH_MAGIC_64, RESERVED, SECTION_LEN, SECTION_NAME,
        SEGMENT_COMMAND_LEN, SEGMENT_NAME, section_in_image, u64_at,
    };

    /// The value of the 64-bit field at `at` of `b`.
    fn u64_field(b: &[u8], at: usize) -> u64 {
        u64_at(b, at).expect("inside the file")
    }

    /// The segments of the image `runtime` makes: `__TEXT` (the headers and 0x10 bytes of
    /// code at 0x3000), `__PUY` (the reserved section at 0x4000) and `__LINKEDIT` (16 bytes of
    /// symbols and 16 of strings at 0x8000, then the signature).
    const TEXT: [u8; 16] = *b"__TEXT\0\0\0\0\0\0\0\0\0\0";
    const CODE: [u8; 16] = *b"__text\0\0\0\0\0\0\0\0\0\0";
    const BASE: u64 = 0x1_0000_0000;

    fn segment_command(
        b: &mut Vec<u8>,
        name: [u8; 16],
        vm: (u64, u64),
        file: (u64, u64),
        section: Option<([u8; 16], u64, u32)>,
    ) {
        let nsects = u32::from(section.is_some());
        let size = SEGMENT_COMMAND_LEN + nsects as usize * SECTION_LEN;
        b.extend_from_slice(&LC_SEGMENT_64.to_le_bytes());
        b.extend_from_slice(&(size as u32).to_le_bytes());
        b.extend_from_slice(&name);
        for v in [vm.0, vm.1, file.0, file.1] {
            b.extend_from_slice(&v.to_le_bytes());
        }
        // maxprot, initprot, nsects, flags
        for v in [1u32, 1, nsects, 0] {
            b.extend_from_slice(&v.to_le_bytes());
        }
        if let Some((sect, size, offset)) = section {
            b.extend_from_slice(&sect);
            b.extend_from_slice(&name);
            let addr = vm.0 + (u64::from(offset) - file.0);
            b.extend_from_slice(&addr.to_le_bytes());
            b.extend_from_slice(&size.to_le_bytes());
            b.extend_from_slice(&offset.to_le_bytes());
            b.extend_from_slice(&[0; 28]);
        }
    }

    /// A small Mach-O executable like the runtime as the linker makes it: the reserved section
    /// right before `__LINKEDIT`, and a signature of 0x20 bytes (not a real one) at its end
    /// when `signed`.
    fn runtime(signed: bool) -> Vec<u8> {
        let mut b = Vec::new();
        b.extend_from_slice(&MH_MAGIC_64.to_le_bytes());
        b.extend_from_slice(&0x0100_000Cu32.to_le_bytes());
        b.extend_from_slice(&0u32.to_le_bytes());
        b.extend_from_slice(&MH_EXECUTE.to_le_bytes());
        b.extend_from_slice(&[0; 16]);
        let linkedit_len = if signed { 0x40 } else { 0x20 };
        segment_command(
            &mut b,
            TEXT,
            (BASE, 0x4000),
            (0, 0x4000),
            Some((CODE, 0x10, 0x3000)),
        );
        segment_command(
            &mut b,
            SEGMENT_NAME,
            (BASE + 0x4000, 0x4000),
            (0x4000, 0x4000),
            Some((SECTION_NAME, RESERVED as u64, 0x4000)),
        );
        segment_command(
            &mut b,
            LINKEDIT,
            (BASE + 0x8000, 0x4000),
            (0x8000, linkedit_len),
            None,
        );
        // LC_SYMTAB: one symbol at 0x8000, 16 bytes of strings at 0x8010
        for v in [lc::SYMTAB, 24, 0x8000, 1, 0x8010, 0x10] {
            b.extend_from_slice(&v.to_le_bytes());
        }
        // LC_FUNCTION_STARTS without data (offset 0 stays 0)
        for v in [lc::FUNCTION_STARTS, 16, 0, 0] {
            b.extend_from_slice(&v.to_le_bytes());
        }
        let mut ncmds = 5;
        if signed {
            for v in [lc::CODE_SIGNATURE, 16, 0x8020, 0x20] {
                b.extend_from_slice(&v.to_le_bytes());
            }
            ncmds += 1;
        }
        let sizeofcmds = (b.len() - HEADER_LEN) as u32;
        b[16..20].copy_from_slice(&(ncmds as u32).to_le_bytes());
        b[20..24].copy_from_slice(&sizeofcmds.to_le_bytes());
        b.resize(0x3000, 0);
        b.extend_from_slice(&[0xC0; 0x10]);
        b.resize(0x8000, 0);
        b.extend_from_slice(&[0x55; 0x10]);
        b.extend_from_slice(b"_main\0\0\0\0\0\0\0\0\0\0\0");
        if signed {
            b.extend_from_slice(&[0xEE; 0x20]);
        }
        b
    }

    /// The fields of the segment `name` of `b`: vmaddr, vmsize, fileoff, filesize.
    fn fields(b: &[u8], name: &[u8; 16]) -> [u64; 4] {
        let h = Headers::parse(b).unwrap();
        let s = h.segment(name).unwrap();
        [s.vmaddr, s.vmsize, s.fileoff, s.filesize]
    }

    /// The 32-bit field `field` of the first load command `cmd` of `b`.
    fn command_field(b: &[u8], cmd: u32, field: usize) -> u32 {
        let h = Headers::parse(b).unwrap();
        u32_at(b, h.command(cmd).unwrap().at + field).unwrap()
    }

    fn be32(b: &[u8], at: usize) -> u32 {
        u32::from_be_bytes(b[at..at + 4].try_into().unwrap())
    }

    fn hex(b: &[u8]) -> String {
        b.iter().map(|x| format!("{x:02x}")).collect()
    }

    // A program smaller than the reserved page goes into it: nothing moves, the section takes
    // the program's length, and the signature is made again at the end of `__LINKEDIT`.
    #[test]
    fn small_program_fills_the_reserved_section() {
        let exe = attach(&runtime(true), b"PUYC-program", "app").unwrap();
        assert_eq!(attached_in_file(&exe), Some(&b"PUYC-program"[..]));
        assert_eq!(&exe[0x3000..0x3010], &[0xC0; 0x10]);
        assert_eq!(
            fields(&exe, &SEGMENT_NAME),
            [BASE + 0x4000, 0x4000, 0x4000, 0x4000]
        );
        assert_eq!(command_field(&exe, lc::SYMTAB, 8), 0x8000);
        assert_eq!(command_field(&exe, lc::SYMTAB, 16), 0x8010);
        assert_eq!(command_field(&exe, lc::FUNCTION_STARTS, 8), 0);
        assert_eq!(&exe[0x8000..0x8010], &[0x55; 0x10]);
        let (at, len) = (
            command_field(&exe, lc::CODE_SIGNATURE, 8),
            command_field(&exe, lc::CODE_SIGNATURE, 12),
        );
        assert_eq!(at, 0x8020);
        assert_eq!(at as usize + len as usize, exe.len());
        assert_eq!(
            fields(&exe, &LINKEDIT),
            [BASE + 0x8000, 0x4000, 0x8000, u64::from(0x20 + len)]
        );
        // The reader of the runtime finds the program in the image as the loader maps it: at
        // the section's address from the start of `__TEXT`
        let (start, len) = section_in_image(&exe[..0x3000]).unwrap().unwrap();
        assert_eq!(&exe[start..start + len], b"PUYC-program");
    }

    // The runtime that reads the program from the file of a compressed executable finds the
    // section from the headers of the file, a large program too; the reserved page of zeros is
    // no program (`docs/spec/build.md` 7.3).
    #[test]
    fn program_is_found_in_the_file() {
        use crate::runtime::payload::macho::locate_in_file;
        let puyc: Vec<u8> = (0..0x5000u32).map(|i| (i % 251) as u8 + 1).collect();
        for program in [&b"PUYC-program"[..], &puyc] {
            let exe = attach(&runtime(true), program, "app").unwrap();
            let (start, len) = locate_in_file(&mut std::io::Cursor::new(&exe))
                .unwrap()
                .unwrap();
            assert_eq!(
                &exe[start as usize..(start + len) as usize],
                program,
                "{}",
                program.len()
            );
        }
        assert_eq!(
            locate_in_file(&mut std::io::Cursor::new(runtime(true))),
            Ok(None)
        );
    }

    // A program larger than the reserved page grows the segment by whole pages, and
    // `__LINKEDIT` and every offset into it move by as many.
    #[test]
    fn large_program_moves_linkedit() {
        let puyc: Vec<u8> = (0..0x5000u32).map(|i| (i % 251) as u8 + 1).collect();
        let exe = attach(&runtime(true), &puyc, "app").unwrap();
        assert_eq!(attached_in_file(&exe), Some(&puyc[..]));
        assert_eq!(
            fields(&exe, &SEGMENT_NAME),
            [BASE + 0x4000, 0x8000, 0x4000, 0x8000]
        );
        let h = Headers::parse(&exe).unwrap();
        let (_, section) = payload_section(&h).unwrap();
        assert_eq!(u64_field(&exe, section.at + 40), 0x5000);
        assert!(exe[0x9000..0xC000].iter().all(|b| *b == 0));
        assert_eq!(command_field(&exe, lc::SYMTAB, 8), 0xC000);
        assert_eq!(command_field(&exe, lc::SYMTAB, 16), 0xC010);
        assert_eq!(command_field(&exe, lc::FUNCTION_STARTS, 8), 0);
        assert_eq!(&exe[0xC000..0xC010], &[0x55; 0x10]);
        assert_eq!(&exe[0xC010..0xC015], b"_main");
        assert_eq!(command_field(&exe, lc::CODE_SIGNATURE, 8), 0xC020);
        let len = command_field(&exe, lc::CODE_SIGNATURE, 12);
        assert_eq!(
            fields(&exe, &LINKEDIT),
            [BASE + 0xC000, 0x4000, 0xC000, u64::from(0x20 + len)]
        );
    }

    // The signature is a code directory (SHA-256 of each page of 4 KiB up to the signature, the
    // hash of the empty requirements in slot -2), the empty requirements and an empty wrapper.
    #[test]
    fn signature_is_ad_hoc() {
        let exe = attach(&runtime(true), b"PUYC", "my-app").unwrap();
        let at = command_field(&exe, lc::CODE_SIGNATURE, 8) as usize;
        let sig = &exe[at..];
        assert_eq!(be32(sig, 0), 0xFADE_0CC0);
        assert_eq!(be32(sig, 4) as usize, sig.len());
        assert_eq!(be32(sig, 8), 3);
        let index: Vec<(u32, u32)> = (0..3)
            .map(|i| (be32(sig, 12 + i * 8), be32(sig, 16 + i * 8)))
            .collect();
        // 9 pages up to 0x8020; 88 + "my-app\0" + 11 hashes = 447 bytes
        assert_eq!(index, [(0, 36), (2, 36 + 447), (0x10000, 36 + 447 + 12)]);
        let d = &sig[36..36 + 447];
        assert_eq!(
            (0..10).map(|i| be32(d, i * 4)).collect::<Vec<_>>(),
            [
                0xFADE_0C02,
                447,
                0x20400,
                2,
                159,
                88,
                2,
                9,
                0x8020,
                0x2002_000C
            ]
        );
        // The executable segment is `__TEXT` of the main executable
        assert_eq!(
            &d[64..88],
            &[
                0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x40, 0, 0, 0, 0, 0, 0, 0, 0, 1
            ]
        );
        assert_eq!(&d[88..95], b"my-app\0");
        // The SHA-256 of the empty requirements, no information list, and the pages
        assert_eq!(
            hex(&d[95..127]),
            "987920904eab650e75788c054aa0b0524e6a80bfc71aa32df8d237a61743f986"
        );
        assert_eq!(&d[127..159], &[0; 32]);
        // The 7th page (0x6000) is zeros of the reserved section
        assert_eq!(
            hex(&d[159 + 6 * 32..159 + 7 * 32]),
            "ad7facb2586fc6e966c004d7d1d16b024f5805ff7cb47c7a85dabd8b48892ca7"
        );
        assert_eq!(
            &sig[36 + 447..],
            &[
                0xFA, 0xDE, 0x0C, 0x01, 0, 0, 0, 12, 0, 0, 0, 0, 0xFA, 0xDE, 0x0B, 0x01, 0, 0, 0, 8
            ]
        );
        // The same input signs the same bytes (`docs/spec/build.md` 2.8)
        assert_eq!(exe, attach(&runtime(true), b"PUYC", "my-app").unwrap());
    }

    // A runtime without a code signature gets the load command of one after the others.
    #[test]
    fn unsigned_runtime_gets_a_signature() {
        let exe = attach(&runtime(false), b"PUYC", "app").unwrap();
        let h = Headers::parse(&exe).unwrap();
        assert_eq!(h.ncmds, 6);
        let c = h.command(lc::CODE_SIGNATURE).unwrap();
        assert_eq!(c.at, HEADER_LEN + h.sizeofcmds - 16);
        assert_eq!(command_field(&exe, lc::CODE_SIGNATURE, 8), 0x8020);
        assert_eq!(be32(&exe, 0x8020), 0xFADE_0CC0);
    }

    // Runtimes the program cannot be attached to.
    #[test]
    fn runtimes_without_room_for_the_program() {
        assert_eq!(
            attach(b"MZ", b"P", "a"),
            Err("it is not a macOS executable")
        );
        let attached = attach(&runtime(true), b"PUYC", "a").unwrap();
        assert_eq!(
            attach(&attached, b"PUYC", "a"),
            Err("it already has a program attached")
        );
        // The section renamed: the runtime has none
        let mut other = runtime(true);
        let h = Headers::parse(&other).unwrap();
        let (_, s) = payload_section(&h).unwrap();
        let at = s.at;
        other[at..at + 9].copy_from_slice(b"__other__");
        assert_eq!(
            attach(&other, b"P", "a"),
            Err("it has no section for the program (`__PUY,__payload`)")
        );
        // `__LINKEDIT` one page further: the segment of the program is not right before it
        let mut gap = runtime(true);
        let h = Headers::parse(&gap).unwrap();
        let l = h.segment(&LINKEDIT).unwrap().at;
        let moved = u64_field(&gap, l + 24) + 0x4000;
        gap[l + 24..l + 32].copy_from_slice(&moved.to_le_bytes());
        assert_eq!(
            attach(&gap, b"P", "a"),
            Err("its segment for the program is not right before `__LINKEDIT`")
        );
        // A signature that does not end the file
        let mut trailing = runtime(true);
        trailing.push(0);
        assert_eq!(
            attach(&trailing, b"P", "a"),
            Err("its code signature is not at its end")
        );
    }

    // Runtimes whose headers are not those of a runtime made for the program.
    #[test]
    fn runtimes_with_broken_headers() {
        let h = Headers::parse(&runtime(true)).unwrap();
        // A command of 16 bytes typed `LC_SYMTAB`: the chain of commands reads, but its string
        // offset would be the next command's kind, moved with `__LINKEDIT`
        let mut short = runtime(true);
        let starts = h.command(lc::FUNCTION_STARTS).unwrap().at;
        short[starts..starts + 4].copy_from_slice(&lc::SYMTAB.to_le_bytes());
        assert_eq!(
            attach(&short, &[1; 0x5000], "a"),
            Err("its load commands cannot be read")
        );
        // `__LINKEDIT` renamed
        let mut renamed = runtime(true);
        let l = h.segment(&LINKEDIT).unwrap().at;
        renamed[l + 8..l + 18].copy_from_slice(b"__OTHEREDI");
        assert_eq!(
            attach(&renamed, b"P", "a"),
            Err("it has no segment `__LINKEDIT`")
        );
        // The section past the end of the file
        let (_, s) = payload_section(&h).unwrap();
        let cut = runtime(true)[..s.offset as usize + 0x10].to_vec();
        assert_eq!(
            attach(&cut, b"P", "a"),
            Err("its section for the program is outside the file")
        );
    }

    // A runtime without a code signature and with no zeros after its load commands has no room
    // for the command of one.
    #[test]
    fn no_room_for_the_signature_command() {
        let mut full = runtime(false);
        let h = Headers::parse(&full).unwrap();
        let end = HEADER_LEN + h.sizeofcmds;
        full[end..end + 16].fill(0xAA);
        assert_eq!(
            attach(&full, b"P", "a"),
            Err("it has no code signature and no room to add one")
        );
    }
}
