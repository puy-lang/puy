//! The executables of Windows (PE32+; `docs/spec/build.md` 3): the program is the contents of a
//! section `.puy`. The form of the headers is shared by the writer (`puy build`) and the reader
//! (the runtime, which finds the section in its own image).
//!
//! Only the fields both sides use are read; the offsets are those of the published PE format.

/// The name of the section that holds the `.puyc`, as it is in the section table.
pub const SECTION_NAME: [u8; 8] = *b".puy\0\0\0\0";

/// The length of a section header.
pub const SECTION_HEADER_LEN: usize = 40;

/// The magic of the optional header of PE32+.
const PE32_PLUS: u16 = 0x20B;

/// Offsets in the optional header of PE32+.
pub mod opt {
    pub const SIZE_OF_INITIALIZED_DATA: usize = 8;
    pub const SECTION_ALIGNMENT: usize = 32;
    pub const FILE_ALIGNMENT: usize = 36;
    pub const SIZE_OF_IMAGE: usize = 56;
    pub const SIZE_OF_HEADERS: usize = 60;
    pub const CHECKSUM: usize = 64;
    pub const NUMBER_OF_RVA_AND_SIZES: usize = 108;
    pub const DATA_DIRECTORIES: usize = 112;
}

/// The data directories `puy build` changes.
pub mod dir {
    pub const RESOURCE: usize = 2;
    pub const CERTIFICATE: usize = 4;
    pub const BOUND_IMPORT: usize = 11;
}

/// The sections `puy build` adds at most: `.puy` and a new `.rsrc` (`docs/spec/build.md` 3.1).
/// The runtime is linked with room for their headers, and its tests check it.
pub const ADDED_SECTIONS: usize = 2;

/// Characteristics of a section of initialized data that is only read.
pub const READ_ONLY_DATA: u32 = 0x4000_0040;

/// Where the headers of a PE32+ image are, and the values of them both sides use.
#[derive(Debug, Clone)]
pub struct Headers {
    /// The offset of the COFF file header (after the signature `PE\0\0`).
    pub coff: usize,
    /// The offset of the optional header.
    pub opt: usize,
    /// The offset of the section table.
    pub sections: usize,
    pub number_of_sections: usize,
    pub section_alignment: u32,
    pub file_alignment: u32,
    pub size_of_image: u32,
    pub size_of_headers: u32,
    /// The number of data directories.
    pub directories: usize,
}

/// A section header.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Section {
    pub name: [u8; 8],
    pub virtual_size: u32,
    pub virtual_address: u32,
    pub raw_size: u32,
    pub raw_pointer: u32,
    pub characteristics: u32,
}

pub fn u16_at(b: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(b.get(at..at + 2)?.try_into().ok()?))
}

pub fn u32_at(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?))
}

impl Headers {
    /// The headers of the image or file `b` (it holds at least the headers), or why it is not a
    /// PE32+ image.
    pub fn parse(b: &[u8]) -> Result<Headers, &'static str> {
        const NOT_PE: &str = "it is not a Windows executable";
        if b.get(..2) != Some(b"MZ") {
            return Err(NOT_PE);
        }
        let pe = u32_at(b, 0x3C).ok_or(NOT_PE)? as usize;
        if b.get(pe..pe.checked_add(4).ok_or(NOT_PE)?) != Some(b"PE\0\0") {
            return Err(NOT_PE);
        }
        let coff = pe + 4;
        let number_of_sections = u16_at(b, coff + 2).ok_or(NOT_PE)? as usize;
        let size_of_optional = u16_at(b, coff + 16).ok_or(NOT_PE)? as usize;
        let opt = coff + 20;
        if u16_at(b, opt) != Some(PE32_PLUS) {
            return Err("it is not a 64-bit Windows executable (PE32+)");
        }
        let word = |at: usize| u32_at(b, opt + at).ok_or(NOT_PE);
        let directories = (word(opt::NUMBER_OF_RVA_AND_SIZES)? as usize)
            .min(size_of_optional.saturating_sub(opt::DATA_DIRECTORIES) / 8);
        let h = Headers {
            coff,
            opt,
            sections: opt + size_of_optional,
            number_of_sections,
            section_alignment: word(opt::SECTION_ALIGNMENT)?,
            file_alignment: word(opt::FILE_ALIGNMENT)?,
            size_of_image: word(opt::SIZE_OF_IMAGE)?,
            size_of_headers: word(opt::SIZE_OF_HEADERS)?,
            directories,
        };
        let end = h.section_table_end();
        if end > b.len() || end > h.size_of_headers as usize {
            return Err("its table of sections is outside its headers");
        }
        if !h.section_alignment.is_power_of_two() || !h.file_alignment.is_power_of_two() {
            return Err("its alignment of sections is not a power of two");
        }
        Ok(h)
    }

    /// Where the section table ends.
    pub fn section_table_end(&self) -> usize {
        self.sections + self.number_of_sections * SECTION_HEADER_LEN
    }

    /// The offset of the data directory `index` (its RVA, then its size).
    pub fn directory_at(&self, index: usize) -> Option<usize> {
        (index < self.directories).then(|| self.opt + opt::DATA_DIRECTORIES + index * 8)
    }

    /// The data directory `index` of `b`: its RVA (a file offset for the certificates) and size.
    pub fn directory(&self, b: &[u8], index: usize) -> (u32, u32) {
        self.directory_at(index)
            .and_then(|at| Some((u32_at(b, at)?, u32_at(b, at + 4)?)))
            .unwrap_or((0, 0))
    }

    /// The sections of `b`, in the order of the table.
    pub fn sections(&self, b: &[u8]) -> Vec<Section> {
        (0..self.number_of_sections)
            .map(|i| {
                let at = self.sections + i * SECTION_HEADER_LEN;
                let w = |o: usize| u32_at(b, at + o).expect("the table is inside the headers");
                Section {
                    name: b[at..at + 8].try_into().expect("8 bytes"),
                    virtual_size: w(8),
                    virtual_address: w(12),
                    raw_size: w(16),
                    raw_pointer: w(20),
                    characteristics: w(36),
                }
            })
            .collect()
    }
}

impl Section {
    /// The header of the section, as it is in the table.
    pub fn header(&self) -> [u8; SECTION_HEADER_LEN] {
        let mut h = [0u8; SECTION_HEADER_LEN];
        h[..8].copy_from_slice(&self.name);
        h[8..12].copy_from_slice(&self.virtual_size.to_le_bytes());
        h[12..16].copy_from_slice(&self.virtual_address.to_le_bytes());
        h[16..20].copy_from_slice(&self.raw_size.to_le_bytes());
        h[20..24].copy_from_slice(&self.raw_pointer.to_le_bytes());
        h[36..40].copy_from_slice(&self.characteristics.to_le_bytes());
        h
    }
}

/// How many more section headers fit after the table of `b`: the bytes up to the end of the
/// headers and the data of the first section, as long as they are 0.
pub fn room(b: &[u8], h: &Headers) -> usize {
    let first_data = h
        .sections(b)
        .iter()
        .filter(|s| s.raw_size != 0)
        .map(|s| s.raw_pointer as usize)
        .min()
        .unwrap_or(usize::MAX);
    let limit = (h.size_of_headers as usize).min(first_data).min(b.len());
    let start = h.section_table_end();
    let empty = b[start..limit.max(start)]
        .iter()
        .position(|x| *x != 0)
        .unwrap_or(limit.saturating_sub(start));
    empty / SECTION_HEADER_LEN
}

/// The section `.puy` of the image `b` loaded in memory: where its `.puyc` is from the start of
/// the image and its length. `Ok(None)` without the section (no program attached).
pub fn locate_in_image(b: &[u8]) -> Result<Option<(usize, usize)>, &'static str> {
    let h = Headers::parse(b)?;
    let Some(s) = h.sections(b).into_iter().find(|s| s.name == SECTION_NAME) else {
        return Ok(None);
    };
    let (start, len) = (s.virtual_address as usize, s.virtual_size as usize);
    match start.checked_add(len) {
        Some(end) if end <= h.size_of_image as usize => Ok(Some((start, len))),
        _ => Err("the section of the program is outside the image"),
    }
}

/// Where the section `.puy` of the PE file `file` is in the file and the length of its `.puyc`
/// (`Ok(None)` without the section).
pub fn locate_in_file<F: std::io::Read + std::io::Seek>(
    file: &mut F,
) -> Result<Option<(u64, u64)>, String> {
    // The headers are read in two steps: enough for `SizeOfHeaders`, then all of them
    let head = super::read_head(file, 0x1000)?;
    let lfanew = u32_at(&head, 0x3C).unwrap_or(0) as usize;
    let size_of_headers = u32_at(&head, lfanew + 4 + 20 + opt::SIZE_OF_HEADERS).unwrap_or(0);
    let head = if size_of_headers as usize > head.len() {
        super::read_head(file, size_of_headers as usize)?
    } else {
        head
    };
    let h = Headers::parse(&head)?;
    let Some(s) = h
        .sections(&head)
        .into_iter()
        .find(|s| s.name == SECTION_NAME)
    else {
        return Ok(None);
    };
    if s.virtual_size > s.raw_size {
        return Err("the section of the program is outside the file".to_string());
    }
    Ok(Some((u64::from(s.raw_pointer), u64::from(s.virtual_size))))
}

/// The `.puyc` in the section `.puy` of this process's executable, mapped by the loader with
/// the image (`docs/spec/build.md` 3.1): `Ok(None)` without the section.
#[cfg(windows)]
pub fn attached_in_this_image() -> Result<Option<&'static [u8]>, &'static str> {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetModuleHandleW(name: *const u16) -> *mut std::ffi::c_void;
    }
    // SAFETY: the module of the process's executable stays loaded as long as the process
    // lives; its headers and sections are mapped readable at the base the loader returns, and
    // the reads stay inside the headers (`SizeOfHeaders`) and the image (`SizeOfImage`).
    unsafe {
        let base = GetModuleHandleW(std::ptr::null()) as *const u8;
        if base.is_null() {
            return Err("cannot find the image of the executable");
        }
        let lfanew = std::ptr::read_unaligned(base.add(0x3C) as *const u32) as usize;
        let headers_len = std::ptr::read_unaligned(
            base.add(lfanew + 4 + 20 + opt::SIZE_OF_HEADERS) as *const u32
        ) as usize;
        let headers = std::slice::from_raw_parts(base, headers_len);
        let Some((start, len)) = locate_in_image(headers)? else {
            return Ok(None);
        };
        Ok(Some(std::slice::from_raw_parts(base.add(start), len)))
    }
}
