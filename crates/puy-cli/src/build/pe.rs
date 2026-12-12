//! The executables of Windows (PE32+; `docs/spec/build.md` 3): the runtime with a section `.puy`
//! that holds the `.puyc`, and its resources made again with the icon, the version information
//! and the manifest (`winres`). The existing sections are not moved: the new ones go after the
//! last, and their headers into the room after the section table.

use crate::runtime::payload::pe::{
    Headers, READ_ONLY_DATA, SECTION_HEADER_LEN, SECTION_NAME, Section, dir, opt, room, u32_at,
};

use super::rsrc;
use super::winres::{self, Resources};

const RSRC_NAME: [u8; 8] = *b".rsrc\0\0\0";

/// The executable made of `runtime` (the bytes of a PE32+ runtime) with `puyc` and the
/// resources `r`, or why it cannot be made of that runtime.
pub fn attach(runtime: &[u8], puyc: &[u8], r: &Resources) -> Result<Vec<u8>, &'static str> {
    make(runtime, Some(puyc), |tree| winres::apply(tree, r))
}

/// `runtime` with the manifest `manifest` in place of its own and no program attached: the
/// runtime a compressed executable unpacks, whose manifest is the one Windows reads when it
/// starts (`docs/spec/build.md` 7.1).
pub fn with_manifest(runtime: &[u8], manifest: &str) -> Result<Vec<u8>, &'static str> {
    make(runtime, None, |tree| winres::set_manifest(tree, manifest))
}

/// `runtime` with its resources changed by `change` and, when given, the section `.puy` with
/// `puyc`.
fn make(
    runtime: &[u8],
    puyc: Option<&[u8]>,
    change: impl FnOnce(&mut rsrc::Tree),
) -> Result<Vec<u8>, &'static str> {
    let h = Headers::parse(runtime)?;
    let sections = h.sections(runtime);
    if sections.iter().any(|s| s.name == SECTION_NAME) {
        return Err("it already has a program attached");
    }
    // The bytes of the image at an RVA, read from the file
    let at = |rva: u32, len: usize| {
        let s = sections.iter().find(|s| {
            rva >= s.virtual_address && rva - s.virtual_address < s.virtual_size.max(s.raw_size)
        })?;
        let off = (rva - s.virtual_address) as usize;
        if off + len > s.raw_size as usize {
            return None;
        }
        let start = s.raw_pointer as usize + off;
        runtime.get(start..start + len)
    };
    let (rsrc_rva, _) = h.directory(runtime, dir::RESOURCE);
    let mut tree = if rsrc_rva == 0 {
        rsrc::Tree::new()
    } else {
        rsrc::parse(rsrc_rva, &at)?
    };
    change(&mut tree);

    let mut out = runtime.to_vec();
    // A signature of the runtime would not hold for the new file: it is dropped (the user signs
    // the executable after the build), and the bytes of a signature at the end go with it
    let (cert_at, cert_len) = h.directory(runtime, dir::CERTIFICATE);
    if cert_len != 0 {
        if cert_at as usize + cert_len as usize == out.len() {
            out.truncate(cert_at as usize);
        }
        set_directory(&mut out, &h, dir::CERTIFICATE, 0, 0);
    }
    // Bound imports live in the headers after the section table, where the new headers go;
    // binding is only a hint to the loader
    let (bound_at, bound_len) = h.directory(runtime, dir::BOUND_IMPORT);
    if bound_len != 0 {
        let (from, to) = (bound_at as usize, bound_at as usize + bound_len as usize);
        if to <= h.size_of_headers as usize {
            out[from..to].fill(0);
        }
        set_directory(&mut out, &h, dir::BOUND_IMPORT, 0, 0);
    }

    let mut next_va = sections
        .iter()
        .map(|s| s.virtual_address + s.virtual_size.max(s.raw_size))
        .max()
        .unwrap_or(h.size_of_headers)
        .next_multiple_of(h.section_alignment);
    let mut added: Vec<Section> = Vec::new();
    let mut add = |out: &mut Vec<u8>, name: [u8; 8], bytes: &[u8], va: u32| {
        let raw_pointer = (out.len() as u32).next_multiple_of(h.file_alignment);
        let raw_size = (bytes.len() as u32).next_multiple_of(h.file_alignment);
        out.resize(raw_pointer as usize, 0);
        out.extend_from_slice(bytes);
        out.resize((raw_pointer + raw_size) as usize, 0);
        added.push(Section {
            name,
            virtual_size: bytes.len() as u32,
            virtual_address: va,
            raw_size,
            raw_pointer,
            characteristics: READ_ONLY_DATA,
        });
    };

    // The resources go back where they were when they fit there, else into a new section
    let old = sections
        .iter()
        .position(|s| rsrc_rva != 0 && s.virtual_address == rsrc_rva);
    let in_place = old.and_then(|i| {
        let s = &sections[i];
        let bytes = rsrc::write(&tree, s.virtual_address);
        let span = sections
            .iter()
            .map(|o| o.virtual_address)
            .filter(|va| *va > s.virtual_address)
            .min()
            .map_or(u32::MAX, |next| next - s.virtual_address);
        (bytes.len() <= s.raw_size as usize && bytes.len() <= span as usize).then_some((i, bytes))
    });
    match in_place {
        Some((i, bytes)) => {
            let s = &sections[i];
            let at = s.raw_pointer as usize;
            out[at..at + s.raw_size as usize].fill(0);
            out[at..at + bytes.len()].copy_from_slice(&bytes);
            let header = h.sections + i * SECTION_HEADER_LEN;
            out[header + 8..header + 12].copy_from_slice(&(bytes.len() as u32).to_le_bytes());
            set_directory(
                &mut out,
                &h,
                dir::RESOURCE,
                s.virtual_address,
                bytes.len() as u32,
            );
        }
        None => {
            let bytes = rsrc::write(&tree, next_va);
            add(&mut out, RSRC_NAME, &bytes, next_va);
            set_directory(&mut out, &h, dir::RESOURCE, next_va, bytes.len() as u32);
            next_va = (next_va + bytes.len() as u32).next_multiple_of(h.section_alignment);
        }
    }
    if let Some(puyc) = puyc {
        add(&mut out, SECTION_NAME, puyc, next_va);
    }

    // The headers of the new sections, in the room after the table, which must be empty
    if room(&out, &h) < added.len() {
        return Err("its table of sections has no room for the sections of the program");
    }
    let table_end = h.section_table_end();
    for (i, s) in added.iter().enumerate() {
        let at = table_end + i * SECTION_HEADER_LEN;
        out[at..at + SECTION_HEADER_LEN].copy_from_slice(&s.header());
    }
    let count = (h.number_of_sections + added.len()) as u16;
    out[h.coff + 2..h.coff + 4].copy_from_slice(&count.to_le_bytes());
    if let Some(last) = added.last() {
        let image =
            (last.virtual_address + last.virtual_size).next_multiple_of(h.section_alignment);
        put_u32(&mut out, h.opt + opt::SIZE_OF_IMAGE, image);
    }
    let initialized = u32_at(&out, h.opt + opt::SIZE_OF_INITIALIZED_DATA).unwrap_or(0)
        + added.iter().map(|s| s.raw_size).sum::<u32>();
    put_u32(&mut out, h.opt + opt::SIZE_OF_INITIALIZED_DATA, initialized);
    // The checksum is made again when the runtime has one
    if u32_at(runtime, h.opt + opt::CHECKSUM) != Some(0) {
        let sum = checksum(&out, h.opt + opt::CHECKSUM);
        put_u32(&mut out, h.opt + opt::CHECKSUM, sum);
    }
    Ok(out)
}

fn put_u32(out: &mut [u8], at: usize, value: u32) {
    out[at..at + 4].copy_from_slice(&value.to_le_bytes());
}

/// Sets the data directory `index` (when the header has it).
fn set_directory(out: &mut [u8], h: &Headers, index: usize, rva: u32, len: u32) {
    if let Some(at) = h.directory_at(index) {
        put_u32(out, at, rva);
        put_u32(out, at + 4, len);
    }
}

/// The checksum of the image `b` whose checksum field is at `field`: the sum of its 16-bit words
/// (the field counted as 0) with the carries folded in, plus the length of the file.
pub fn checksum(b: &[u8], field: usize) -> u32 {
    let mut sum: u64 = 0;
    for (i, chunk) in b.chunks(2).enumerate() {
        let at = i * 2;
        if at >= field && at < field + 4 {
            continue;
        }
        let word = u16::from_le_bytes([chunk[0], *chunk.get(1).unwrap_or(&0)]);
        sum += u64::from(word);
        sum = (sum & 0xFFFF) + (sum >> 16);
    }
    sum = (sum & 0xFFFF) + (sum >> 16);
    (sum as u32).wrapping_add(b.len() as u32)
}

/// The `.puyc` in the section `.puy` of the executable file `b` (for the tests).
#[cfg(test)]
pub fn attached_in_file(b: &[u8]) -> Option<&[u8]> {
    let h = Headers::parse(b).ok()?;
    let s = h.sections(b).into_iter().find(|s| s.name == SECTION_NAME)?;
    b.get(s.raw_pointer as usize..(s.raw_pointer + s.virtual_size) as usize)
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::build::winres::VersionInfo;

    /// A small PE32+ image: the DOS header, the headers with `sections` (name, size of the
    /// data, characteristics), file alignment 0x200, section alignment 0x1000, headers of
    /// `headers` bytes.
    pub fn image(sections: &[(&str, usize)], headers: usize, checksum: u32) -> Vec<u8> {
        let mut b = vec![0u8; headers];
        b[..2].copy_from_slice(b"MZ");
        b[0x3C..0x40].copy_from_slice(&0x40u32.to_le_bytes());
        b[0x40..0x44].copy_from_slice(b"PE\0\0");
        let coff = 0x44;
        b[coff..coff + 2].copy_from_slice(&0x8664u16.to_le_bytes());
        b[coff + 2..coff + 4].copy_from_slice(&(sections.len() as u16).to_le_bytes());
        b[coff + 16..coff + 18].copy_from_slice(&240u16.to_le_bytes());
        let o = coff + 20;
        b[o..o + 2].copy_from_slice(&0x20Bu16.to_le_bytes());
        put_u32(&mut b, o + opt::SECTION_ALIGNMENT, 0x1000);
        put_u32(&mut b, o + opt::FILE_ALIGNMENT, 0x200);
        put_u32(&mut b, o + opt::SIZE_OF_HEADERS, headers as u32);
        put_u32(&mut b, o + opt::CHECKSUM, checksum);
        put_u32(&mut b, o + opt::NUMBER_OF_RVA_AND_SIZES, 16);
        let mut va = 0x1000u32;
        for (i, (name, len)) in sections.iter().enumerate() {
            let raw_pointer = b.len() as u32;
            let raw_size = (*len as u32).next_multiple_of(0x200);
            let mut n = [0u8; 8];
            n[..name.len()].copy_from_slice(name.as_bytes());
            let s = Section {
                name: n,
                virtual_size: *len as u32,
                virtual_address: va,
                raw_size,
                raw_pointer,
                characteristics: READ_ONLY_DATA,
            };
            let at = o + 240 + i * SECTION_HEADER_LEN;
            b[at..at + SECTION_HEADER_LEN].copy_from_slice(&s.header());
            b.resize((raw_pointer + raw_size) as usize, 0);
            b[raw_pointer as usize..raw_pointer as usize + len].fill(i as u8 + 1);
            va = (va + *len as u32).next_multiple_of(0x1000);
        }
        put_u32(&mut b, o + opt::SIZE_OF_IMAGE, va);
        b
    }

    pub fn version() -> VersionInfo {
        VersionInfo {
            numbers: [1, 2, 3],
            strings: vec![("FileVersion", "1.2.3".to_string())],
        }
    }

    pub fn resources() -> Resources {
        Resources {
            icon: None,
            version: winres::version_info(&version()).expect("short strings"),
            manifest: "<assembly/>".to_string(),
        }
    }

    // The program goes into a new section `.puy` after the last one, and a new `.rsrc` before
    // it holds the resources; the counts, the size of the image and the directory follow.
    #[test]
    fn sections_are_added_after_the_last() {
        let runtime = image(&[(".text", 0x300), (".data", 0x10)], 0x400, 0);
        let exe = attach(&runtime, b"PUYC-program", &resources()).unwrap();
        assert_eq!(&exe[..runtime.len()][..0x40], &runtime[..0x40]);
        let h = Headers::parse(&exe).unwrap();
        let names: Vec<(String, u32, u32, u32, u32)> = h
            .sections(&exe)
            .iter()
            .map(|s| {
                (
                    String::from_utf8_lossy(&s.name)
                        .trim_end_matches('\0')
                        .to_string(),
                    s.virtual_address,
                    s.virtual_size,
                    s.raw_pointer,
                    s.raw_size,
                )
            })
            .collect();
        let rsrc_len = names[2].2;
        assert_eq!(
            names,
            [
                (".text".to_string(), 0x1000, 0x300, 0x400, 0x400),
                (".data".to_string(), 0x2000, 0x10, 0x800, 0x200),
                (".rsrc".to_string(), 0x3000, rsrc_len, 0xA00, 0x200),
                (".puy".to_string(), 0x4000, 12, 0xC00, 0x200),
            ]
        );
        assert_eq!(h.size_of_image, 0x5000);
        assert_eq!(h.directory(&exe, dir::RESOURCE), (0x3000, rsrc_len));
        assert_eq!(attached_in_file(&exe), Some(&b"PUYC-program"[..]));
        assert_eq!(exe.len(), 0xE00);
        // The reader of the runtime finds the program in the image as the loader maps it
        let mut mapped = vec![0u8; h.size_of_image as usize];
        mapped[..0x400].copy_from_slice(&exe[..0x400]);
        for s in h.sections(&exe) {
            let (va, raw) = (s.virtual_address as usize, s.raw_pointer as usize);
            let n = s.virtual_size.min(s.raw_size) as usize;
            mapped[va..va + n].copy_from_slice(&exe[raw..raw + n]);
        }
        let (start, len) = crate::runtime::payload::pe::locate_in_image(&mapped)
            .unwrap()
            .unwrap();
        assert_eq!(&mapped[start..start + len], b"PUYC-program");
    }

    // The runtime a compressed executable unpacks gets only the manifest, in a new `.rsrc`
    // without a section `.puy`, and the size of the image covers it (`docs/spec/build.md` 7.1).
    #[test]
    fn manifest_alone_is_written_without_a_program() {
        let runtime = image(&[(".text", 0x300)], 0x400, 0);
        let exe = with_manifest(&runtime, "<assembly dpi/>").unwrap();
        let h = Headers::parse(&exe).unwrap();
        let sections = h.sections(&exe);
        let names: Vec<&[u8]> = sections.iter().map(|s| &s.name[..]).collect();
        assert_eq!(names, [&b".text\0\0\0"[..], &RSRC_NAME[..]]);
        assert_eq!(attached_in_file(&exe), None);
        assert_eq!(h.size_of_image, 0x3000);
        let (rva, len) = h.directory(&exe, dir::RESOURCE);
        let raw = sections[1].raw_pointer as usize;
        let at = |r: u32, n: usize| {
            let start = raw + (r - rva) as usize;
            exe.get(start..start + n)
        };
        let back = rsrc::parse(rva, &at).unwrap();
        assert_eq!(len, sections[1].virtual_size);
        assert_eq!(
            back[&rsrc::Key::Id(rsrc::RT_MANIFEST)][&rsrc::Key::Id(1)][&rsrc::Key::Id(0x409)].data,
            b"<assembly dpi/>"
        );
        assert_eq!(back.len(), 1, "only the manifest");
    }

    // The runtime that reads the program from the file of a compressed executable finds the
    // section `.puy` from the headers of the file (`docs/spec/build.md` 7.3).
    #[test]
    fn program_is_found_in_the_file() {
        let runtime = image(&[(".text", 0x300)], 0x400, 0);
        let exe = attach(&runtime, b"PUYC-program", &resources()).unwrap();
        let mut file = std::io::Cursor::new(&exe);
        let (start, len) = crate::runtime::payload::pe::locate_in_file(&mut file)
            .unwrap()
            .unwrap();
        assert_eq!(
            &exe[start as usize..(start + len) as usize],
            b"PUYC-program"
        );
        let mut plain = std::io::Cursor::new(&runtime);
        assert_eq!(
            crate::runtime::payload::pe::locate_in_file(&mut plain),
            Ok(None)
        );
    }

    // The resources of the runtime are read and written again in their own section when they
    // fit; the resources of other types stay.
    #[test]
    fn resources_are_rewritten_in_place() {
        let mut tree = rsrc::Tree::new();
        tree.entry(rsrc::Key::Id(rsrc::RT_MANIFEST))
            .or_default()
            .entry(rsrc::Key::Id(1))
            .or_default()
            .insert(
                rsrc::Key::Id(0x409),
                rsrc::Leaf {
                    data: b"<old/>".to_vec(),
                    codepage: 0,
                },
            );
        tree.entry(rsrc::Key::Id(10))
            .or_default()
            .entry(rsrc::Key::Id(5))
            .or_default()
            .insert(
                rsrc::Key::Id(0),
                rsrc::Leaf {
                    data: b"kept".to_vec(),
                    codepage: 0,
                },
            );
        let bytes = rsrc::write(&tree, 0x2000);
        let mut runtime = image(&[(".text", 0x10), (".rsrc", 0x800)], 0x400, 0);
        let h = Headers::parse(&runtime).unwrap();
        let raw = h.sections(&runtime)[1].raw_pointer as usize;
        runtime[raw..raw + 0x800].fill(0);
        runtime[raw..raw + bytes.len()].copy_from_slice(&bytes);
        set_directory(&mut runtime, &h, dir::RESOURCE, 0x2000, bytes.len() as u32);
        let exe = attach(&runtime, b"P", &resources()).unwrap();
        let h = Headers::parse(&exe).unwrap();
        let sections = h.sections(&exe);
        assert_eq!(sections.len(), 3, "only `.puy` is added");
        let (rva, len) = h.directory(&exe, dir::RESOURCE);
        assert_eq!((rva, len), (0x2000, sections[1].virtual_size));
        let at = |r: u32, n: usize| {
            let start = raw + (r - 0x2000) as usize;
            exe.get(start..start + n)
        };
        let back = rsrc::parse(0x2000, &at).unwrap();
        let leaf = |ty: u16, name: u16, lang: u16| {
            back[&rsrc::Key::Id(ty)][&rsrc::Key::Id(name)][&rsrc::Key::Id(lang)]
                .data
                .clone()
        };
        assert_eq!(leaf(rsrc::RT_MANIFEST, 1, 0x409), b"<assembly/>");
        assert_eq!(leaf(10, 5, 0), b"kept");
        assert_eq!(
            leaf(rsrc::RT_VERSION, 1, 0x409),
            winres::version_info(&version()).expect("short strings")
        );
    }

    // Headers with no room after the table for two more section headers make no executable.
    #[test]
    fn no_room_for_the_sections() {
        // 0x40 + 4 + 20 + 240 = 0x148; four headers end at 0x1E8, two more need 0x238
        let runtime = image(&[(".a", 1), (".b", 1), (".c", 1), (".d", 1)], 0x200, 0);
        assert_eq!(
            attach(&runtime, b"P", &resources()),
            Err("its table of sections has no room for the sections of the program")
        );
        assert_eq!(
            attach(b"MZ", b"P", &resources()),
            Err("it is not a Windows executable")
        );
    }

    // A runtime with a checksum gets the checksum of the new file; the published example of the
    // algorithm: the sum of the words with the carries folded, plus the length.
    #[test]
    fn checksum_is_made_again() {
        assert_eq!(checksum(&[1, 0, 2, 0, 0xAA, 0xBB, 0xCC, 0xDD, 3], 4), 6 + 9);
        assert_eq!(checksum(&[0xFF, 0xFF, 0x02, 0x00], 100), 2 + 4);
        let runtime = image(&[(".text", 0x10)], 0x400, 1);
        let exe = attach(&runtime, b"P", &resources()).unwrap();
        let h = Headers::parse(&exe).unwrap();
        let field = h.opt + opt::CHECKSUM;
        assert_eq!(u32_at(&exe, field), Some(checksum(&exe, field)));
        assert_ne!(u32_at(&exe, field), Some(1));
    }
}
