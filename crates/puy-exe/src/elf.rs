//! The executables of ELF (Linux; `docs/spec/build.md` 2.5): the runtime with the `.puyc` and a
//! footer appended (the form is in `puy_runtime_native::payload`, which the runtime reads).

/// The runtime's bytes `runtime` with `puyc` attached.
pub fn attach(runtime: &[u8], puyc: &[u8]) -> Vec<u8> {
    puy_host::payload::attach(runtime, puyc)
}

/// The dynamic section of a 64-bit little-endian ELF file, which says what it takes from the shared
/// libraries of the system. Every read is checked against the end of the file.
struct Dynamic<'a> {
    file: &'a [u8],
    /// The segments that are loaded: the offset in the file, the address and the size in the file
    loaded: Vec<(usize, usize, usize)>,
    /// Where the section is in the file, and its size
    section: (usize, usize),
}

const NOT_ELF: &str = "it is not a 64-bit shared library of Linux";
const BROKEN: &str = "its dynamic section cannot be read";

impl<'a> Dynamic<'a> {
    /// `None` when the file has none: it is linked statically.
    fn read(file: &'a [u8]) -> Result<Option<Dynamic<'a>>, &'static str> {
        // The ident: the magic number, 64 bits, little endian
        if !file.starts_with(b"\x7fELF\x02\x01") {
            return Err(NOT_ELF);
        }
        Dynamic::parse(file).ok_or(BROKEN)
    }

    fn parse(file: &'a [u8]) -> Option<Option<Dynamic<'a>>> {
        const PT_LOAD: u32 = 1;
        const PT_DYNAMIC: u32 = 2;
        let mut dynamic = Dynamic {
            file,
            loaded: Vec::new(),
            section: (0, 0),
        };
        let headers = dynamic.offset_at(32)?;
        let (size, count) = (
            usize::from(dynamic.u16_at(54)?),
            usize::from(dynamic.u16_at(56)?),
        );
        let mut section = None;
        for i in 0..count {
            let at = headers.checked_add(i * size)?;
            let kind = dynamic.u32_at(at)?;
            let segment = (
                dynamic.offset_at(at.checked_add(8)?)?,
                dynamic.offset_at(at.checked_add(16)?)?,
                dynamic.offset_at(at.checked_add(32)?)?,
            );
            match kind {
                PT_LOAD => dynamic.loaded.push(segment),
                PT_DYNAMIC if section.is_none() => section = Some((segment.0, segment.2)),
                _ => {}
            }
        }
        let Some((at, len)) = section else {
            return Some(None);
        };
        // The size is as the file says it: the table does not reach past the end of the file
        dynamic.section = (at, len.min(file.len().saturating_sub(at)));
        Some(Some(dynamic))
    }

    fn bytes(&self, at: usize, len: usize) -> Option<&'a [u8]> {
        self.file.get(at..at.checked_add(len)?)
    }

    fn u16_at(&self, at: usize) -> Option<u16> {
        Some(u16::from_le_bytes(self.bytes(at, 2)?.try_into().ok()?))
    }

    fn u32_at(&self, at: usize) -> Option<u32> {
        Some(u32::from_le_bytes(self.bytes(at, 4)?.try_into().ok()?))
    }

    fn offset_at(&self, at: usize) -> Option<usize> {
        let v = u64::from_le_bytes(self.bytes(at, 8)?.try_into().ok()?);
        usize::try_from(v).ok()
    }

    /// The offset in the file of the address `address`.
    fn in_file(&self, address: usize) -> Option<usize> {
        self.loaded.iter().find_map(|&(offset, start, len)| {
            let into = address.checked_sub(start).filter(|&i| i < len)?;
            offset.checked_add(into)
        })
    }

    /// The values of the entries `tag`.
    fn entries(&self, tag: usize) -> impl Iterator<Item = usize> {
        let (start, len) = self.section;
        (0..len / 16)
            .map_while(move |i| start.checked_add(i * 16))
            .map_while(|at| Some((self.offset_at(at)?, self.offset_at(at.checked_add(8)?)?)))
            // The entry of tag 0 ends the table
            .take_while(|(found, _)| *found != 0)
            .filter(move |(found, _)| *found == tag)
            .map(|(_, value)| value)
    }

    /// The string `at` of the string table.
    fn string(&self, at: usize) -> Option<&'a [u8]> {
        const DT_STRTAB: usize = 5;
        let strings = self.in_file(self.entries(DT_STRTAB).next()?)?;
        let string = self.file.get(strings.checked_add(at)?..)?;
        Some(&string[..string.iter().position(|&b| b == 0)?])
    }
}

/// The names of the shared libraries that the shared library `library` needs loaded with it
/// (`libc.so.6`).
pub fn needed_libraries(library: &[u8]) -> Result<Vec<String>, &'static str> {
    const DT_NEEDED: usize = 1;
    let Some(dynamic) = Dynamic::read(library)? else {
        return Ok(Vec::new());
    };
    dynamic
        .entries(DT_NEEDED)
        .map(|at| Some(String::from_utf8_lossy(dynamic.string(at)?).into_owned()))
        .collect::<Option<_>>()
        .ok_or(BROKEN)
}

/// The lowest version of glibc (major, minor) that has every symbol the shared library or the
/// executable `library` takes from it, from the versions its dynamic section asks for. `None`
/// when it asks for none.
pub fn needed_glibc(library: &[u8]) -> Result<Option<(u16, u16)>, &'static str> {
    const DT_VERNEED: usize = 0x6fff_fffe;
    let Some(d) = Dynamic::read(library)? else {
        return Ok(None);
    };
    let Some(needs) = d.entries(DT_VERNEED).next() else {
        return Ok(None);
    };
    let read = || {
        let mut newest: Option<(u16, u16)> = None;
        let mut need = d.in_file(needs)?;
        // Each file it takes symbols of, and the versions it asks of the file. Every step goes
        // forward, so that a broken chain ends at the end of the file
        loop {
            let versions = d.u16_at(need.checked_add(2)?)?;
            let mut version = need.checked_add(d.u32_at(need.checked_add(8)?)? as usize)?;
            for _ in 0..versions {
                let name = d.string(d.u32_at(version.checked_add(8)?)? as usize)?;
                newest = newest.max(glibc_version(name));
                match d.u32_at(version.checked_add(12)?)? {
                    0 => break,
                    next => version = version.checked_add(next as usize)?,
                }
            }
            match d.u32_at(need.checked_add(12)?)? {
                0 => break,
                next => need = need.checked_add(next as usize)?,
            }
        }
        Some(newest)
    };
    read().ok_or(BROKEN)
}

/// The version `name` of the symbols of glibc (`GLIBC_2.34`; a third number does not count).
/// `None` for a name that is no version (`GLIBC_PRIVATE`), but for the one that stands for the
/// packed relocations, which glibc reads since 2.36.
fn glibc_version(name: &[u8]) -> Option<(u16, u16)> {
    let numbers = std::str::from_utf8(name).ok()?.strip_prefix("GLIBC_")?;
    if numbers == "ABI_DT_RELR" {
        return Some((2, 36));
    }
    let mut numbers = numbers.split('.').map(|n| n.parse().ok());
    Some((numbers.next()??, numbers.next()??))
}

#[cfg(test)]
mod tests {
    use super::{needed_glibc, needed_libraries};

    /// A shared library that asks for `versions` of one file: a header, one `PT_LOAD` of the whole
    /// file at address 0x1000, and a `PT_DYNAMIC`.
    fn library(versions: &[&str]) -> Vec<u8> {
        const ADDRESS: u64 = 0x1000;
        let (dynamic, needs) = (64 + 2 * 56, 64 + 2 * 56 + 48);
        let strings = needs + 16 + versions.len() * 16;
        let mut names = vec![0u8];
        let mut need = Vec::new();
        for (field, bytes) in [(1u16, 2), (versions.len() as u16, 2)] {
            need.extend_from_slice(&field.to_le_bytes()[..bytes]);
        }
        need.extend([0u32, 16, 0].iter().flat_map(|v| v.to_le_bytes()));
        for (i, v) in versions.iter().enumerate() {
            let next = if i + 1 == versions.len() { 0u32 } else { 16 };
            let fields = [0u32, 0, names.len() as u32, next];
            need.extend(fields.iter().flat_map(|v| v.to_le_bytes()));
            names.extend_from_slice(v.as_bytes());
            names.push(0);
        }
        let total = (strings + names.len()) as u64;
        let mut b = b"\x7fELF\x02\x01\x01".to_vec();
        b.resize(64, 0);
        b[32..40].copy_from_slice(&64u64.to_le_bytes());
        b[54..56].copy_from_slice(&56u16.to_le_bytes());
        b[56..58].copy_from_slice(&2u16.to_le_bytes());
        for (kind, offset, size) in [(1u64, 0u64, total), (2, dynamic as u64, 48)] {
            let address = ADDRESS + offset;
            for v in [kind, offset, address, address, size, size, 8] {
                b.extend_from_slice(&v.to_le_bytes());
            }
        }
        for (tag, v) in [
            (0x6fff_fffeu64, ADDRESS + needs as u64),
            (5, ADDRESS + strings as u64),
            (0, 0),
        ] {
            b.extend_from_slice(&tag.to_le_bytes());
            b.extend_from_slice(&v.to_le_bytes());
        }
        b.extend(need);
        b.extend(names);
        b
    }

    // The newest version counts by its numbers, not as text; names that are no version do not.
    #[test]
    fn newest_glibc_by_its_numbers() {
        for (versions, newest) in [
            (
                &["GLIBC_2.2.5", "GLIBC_2.34", "GLIBC_2.4"][..],
                Some((2, 34)),
            ),
            (&["GLIBC_2.9", "GLIBC_2.17", "GLIBC_PRIVATE"], Some((2, 17))),
            (&["GLIBC_2.4", "GLIBC_ABI_DT_RELR"], Some((2, 36))),
            (&["GCC_3.0"], None),
        ] {
            let found = needed_glibc(&library(versions));
            assert_eq!(found, Ok(newest), "{versions:?}");
        }
    }

    // The libraries it needs, by the names in its string table.
    #[test]
    fn libraries_it_needs() {
        let mut library = library(&["GLIBC_2.34"]);
        assert_eq!(needed_libraries(&library), Ok(vec![]));
        // The first entry (`DT_VERNEED`) becomes `DT_NEEDED` of the string at 1
        let dynamic = 64 + 2 * 56;
        library[dynamic..dynamic + 16].fill(0);
        library[dynamic] = 1;
        library[dynamic + 8] = 1;
        assert_eq!(
            needed_libraries(&library),
            Ok(vec!["GLIBC_2.34".to_string()])
        );
    }

    // A dynamic section that says it is larger than the file is read to the end of the file only,
    // so that a broken library does not keep the reader busy.
    #[test]
    fn dynamic_section_larger_than_the_file_ends() {
        let mut broken = library(&["GLIBC_2.34"]);
        // The kind of the first entry (`DT_VERNEED`) and the size of the segment in the file
        broken[64 + 2 * 56] = 0;
        broken[64 + 56 + 32..64 + 56 + 40].copy_from_slice(&u64::MAX.to_le_bytes());
        assert_eq!(needed_glibc(&broken), Ok(None));
    }

    // A file cut anywhere is an error or has no version, never a panic.
    #[test]
    fn cut_library_does_not_panic() {
        let whole = library(&["GLIBC_2.2.5", "GLIBC_2.34"]);
        for len in 0..whole.len() {
            assert_ne!(needed_glibc(&whole[..len]), Ok(Some((2, 34))), "{len}");
        }
    }
}
