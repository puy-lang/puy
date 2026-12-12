//! The executables of macOS (64-bit Mach-O; `docs/spec/build.md` 4): the program is the contents
//! of the section `__PUY,__payload`, which the runtime is linked with as a reserved page of zeros.
//! The form of the headers is shared by the writer (`puy build`) and the reader (the runtime,
//! which finds the section in its own image).
//!
//! Only the fields both sides use are read; the offsets are those of the published Mach-O format
//! (little-endian, as on x86_64 and arm64).

/// The name of the segment that holds the program, as it is in its load command.
pub const SEGMENT_NAME: [u8; 16] = *b"__PUY\0\0\0\0\0\0\0\0\0\0\0";

/// The name of the section that holds the program.
pub const SECTION_NAME: [u8; 16] = *b"__payload\0\0\0\0\0\0\0";

/// The size of the section the runtime is linked with (one page of arm64), all zeros until a
/// program is attached.
pub const RESERVED: usize = crate::MACOS_PAYLOAD_RESERVED;

/// The alignment of the segments `puy build` grows and moves: the page of arm64, a multiple of
/// the page of x86_64.
pub const PAGE: u64 = 0x4000;

/// The magic of a 64-bit Mach-O file.
pub const MH_MAGIC_64: u32 = 0xFEED_FACF;

/// The type of file of an executable.
pub const MH_EXECUTE: u32 = 2;

/// The length of the header of a 64-bit Mach-O file.
pub const HEADER_LEN: usize = 32;

/// The load command of a 64-bit segment.
pub const LC_SEGMENT_64: u32 = 0x19;

/// The length of a segment command, without its sections.
pub const SEGMENT_COMMAND_LEN: usize = 72;

/// The length of a section header in a segment command.
pub const SECTION_LEN: usize = 80;

pub fn u32_at(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(
        b.get(at..at.checked_add(4)?)?.try_into().ok()?,
    ))
}

pub fn u64_at(b: &[u8], at: usize) -> Option<u64> {
    Some(u64::from_le_bytes(
        b.get(at..at.checked_add(8)?)?.try_into().ok()?,
    ))
}

/// A load command: where it is in the file and its kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Command {
    pub at: usize,
    pub cmd: u32,
    pub size: usize,
}

/// A segment command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Segment {
    /// Where its command is.
    pub at: usize,
    pub name: [u8; 16],
    pub vmaddr: u64,
    pub vmsize: u64,
    pub fileoff: u64,
    pub filesize: u64,
    pub sections: Vec<Section>,
}

/// A section header of a segment command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Section {
    /// Where its header is.
    pub at: usize,
    pub name: [u8; 16],
    pub addr: u64,
    pub size: u64,
    pub offset: u32,
}

/// The header and load commands of a 64-bit Mach-O executable.
#[derive(Debug, Clone)]
pub struct Headers {
    pub cputype: u32,
    pub ncmds: usize,
    pub sizeofcmds: usize,
    pub commands: Vec<Command>,
    pub segments: Vec<Segment>,
}

impl Headers {
    /// The headers of the file or image `b` (it holds at least the load commands), or why it is
    /// not a 64-bit Mach-O executable.
    pub fn parse(b: &[u8]) -> Result<Headers, &'static str> {
        const NOT_MACHO: &str = "it is not a macOS executable";
        const BROKEN: &str = "its load commands cannot be read";
        if u32_at(b, 0) != Some(MH_MAGIC_64) || u32_at(b, 12) != Some(MH_EXECUTE) {
            return Err(NOT_MACHO);
        }
        let cputype = u32_at(b, 4).ok_or(NOT_MACHO)?;
        let ncmds = u32_at(b, 16).ok_or(NOT_MACHO)? as usize;
        let sizeofcmds = u32_at(b, 20).ok_or(NOT_MACHO)? as usize;
        let end = HEADER_LEN.checked_add(sizeofcmds).ok_or(BROKEN)?;
        if end > b.len() {
            return Err(BROKEN);
        }
        let mut commands = Vec::with_capacity(ncmds);
        let mut segments = Vec::new();
        let mut at = HEADER_LEN;
        for _ in 0..ncmds {
            let cmd = u32_at(b, at).ok_or(BROKEN)?;
            let size = u32_at(b, at + 4).ok_or(BROKEN)? as usize;
            if size < 8 || at + size > end {
                return Err(BROKEN);
            }
            if cmd == LC_SEGMENT_64 {
                segments.push(segment(b, at, size).ok_or(BROKEN)?);
            }
            commands.push(Command { at, cmd, size });
            at += size;
        }
        Ok(Headers {
            cputype,
            ncmds,
            sizeofcmds,
            commands,
            segments,
        })
    }

    /// The segment named `name`.
    pub fn segment(&self, name: &[u8; 16]) -> Option<&Segment> {
        self.segments.iter().find(|s| &s.name == name)
    }

    /// The first load command of the kind `cmd`.
    pub fn command(&self, cmd: u32) -> Option<Command> {
        self.commands.iter().copied().find(|c| c.cmd == cmd)
    }
}

/// The segment command at `at` (of `size` bytes) with its sections.
fn segment(b: &[u8], at: usize, size: usize) -> Option<Segment> {
    let nsects = u32_at(b, at + 64)? as usize;
    if SEGMENT_COMMAND_LEN + nsects.checked_mul(SECTION_LEN)? > size {
        return None;
    }
    let sections = (0..nsects)
        .map(|i| {
            let s = at + SEGMENT_COMMAND_LEN + i * SECTION_LEN;
            Some(Section {
                at: s,
                name: b.get(s..s + 16)?.try_into().ok()?,
                addr: u64_at(b, s + 32)?,
                size: u64_at(b, s + 40)?,
                offset: u32_at(b, s + 48)?,
            })
        })
        .collect::<Option<Vec<_>>>()?;
    Some(Segment {
        at,
        name: b.get(at + 8..at + 24)?.try_into().ok()?,
        vmaddr: u64_at(b, at + 24)?,
        vmsize: u64_at(b, at + 32)?,
        fileoff: u64_at(b, at + 40)?,
        filesize: u64_at(b, at + 48)?,
        sections,
    })
}

/// The section `__PUY,__payload` of `h`, with its segment.
pub fn payload_section(h: &Headers) -> Option<(&Segment, &Section)> {
    let segment = h.segment(&SEGMENT_NAME)?;
    let section = segment.sections.iter().find(|s| s.name == SECTION_NAME)?;
    Some((segment, section))
}

/// The section `__PUY,__payload` of the image whose headers are `headers` (from the Mach-O
/// header on): where it is from the header and its length, read as the loader mapped it. `None`
/// without the section.
pub fn section_in_image(headers: &[u8]) -> Result<Option<(usize, usize)>, &'static str> {
    const OUTSIDE: &str = "the section of the program is outside its segment";
    let h = Headers::parse(headers)?;
    let Some((segment, section)) = payload_section(&h) else {
        return Ok(None);
    };
    // The header is mapped at the start of the segment of the file's first bytes (`__TEXT`)
    let text = h
        .segments
        .iter()
        .find(|s| s.fileoff == 0 && s.filesize != 0)
        .ok_or("it has no segment that maps its headers")?;
    let in_segment = section.addr >= segment.vmaddr
        && section
            .addr
            .checked_add(section.size)
            .is_some_and(|end| end <= segment.vmaddr.saturating_add(segment.vmsize));
    if !in_segment || section.addr < text.vmaddr {
        return Err(OUTSIDE);
    }
    let start = usize::try_from(section.addr - text.vmaddr).map_err(|_| OUTSIDE)?;
    let len = usize::try_from(section.size).map_err(|_| OUTSIDE)?;
    Ok(Some((start, len)))
}

/// Whether the contents of the section are those of a runtime without a program: a `.puyc` starts
/// with its magic `PUYC`, and the reserved page is zeros.
pub fn is_empty(contents: &[u8]) -> bool {
    contents.first().is_none_or(|b| *b == 0)
}

/// Where the section `__PUY,__payload` of the Mach-O file `file` is in the file and its length
/// (`Ok(None)` without the section or with the reserved page of zeros).
pub fn locate_in_file<F: std::io::Read + std::io::Seek>(
    file: &mut F,
) -> Result<Option<(u64, u64)>, String> {
    let head = super::read_head(file, HEADER_LEN)?;
    let sizeofcmds = u32_at(&head, 20).unwrap_or(0) as usize;
    let head = super::read_head(file, HEADER_LEN + sizeofcmds)?;
    let h = Headers::parse(&head)?;
    let Some((_, section)) = payload_section(&h) else {
        return Ok(None);
    };
    let (start, len) = (u64::from(section.offset), section.size);
    let first = super::read_range(file, start, len.min(1))?;
    Ok((!is_empty(&first)).then_some((start, len)))
}

/// The `.puyc` in the section `__PUY,__payload` of this process's executable, mapped by the
/// loader with the image (`docs/spec/build.md` 4.4): `Ok(None)` without a program.
#[cfg(target_os = "macos")]
pub fn attached_in_this_image() -> Result<Option<&'static [u8]>, &'static str> {
    unsafe extern "C" {
        /// The Mach-O header of the main executable, which the linker defines.
        #[link_name = "_mh_execute_header"]
        static MH_EXECUTE_HEADER: u8;
    }
    // SAFETY: the header of the main executable and its load commands stay mapped readable as
    // long as the process lives (`__TEXT` starts with them), the slice of the headers ends at
    // `sizeofcmds`, and the section is read only inside its segment, which the loader mapped.
    unsafe {
        let base = &raw const MH_EXECUTE_HEADER;
        let sizeofcmds = std::ptr::read_unaligned(base.add(20) as *const u32) as usize;
        let headers = std::slice::from_raw_parts(base, HEADER_LEN + sizeofcmds);
        let Some((start, len)) = section_in_image(headers)? else {
            return Ok(None);
        };
        let contents = std::slice::from_raw_parts(base.add(start), len);
        Ok((!is_empty(contents)).then_some(contents))
    }
}
