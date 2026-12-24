//! The executables of ELF (Linux; `docs/spec/build.md` 2.5): the runtime with the `.puyc` and a
//! footer appended (the form is in `puy_runtime_native::payload`, which the runtime reads).

/// The runtime's bytes `runtime` with `puyc` attached.
pub fn attach(runtime: &[u8], puyc: &[u8]) -> Vec<u8> {
    puy_host::payload::attach(runtime, puyc)
}

/// The lowest version of glibc that has every symbol the 64-bit little-endian shared library
/// `library` takes from it (`2.34`), from the versions its dynamic section asks for. `None` when it
/// asks for none.
pub fn needed_glibc(library: &[u8]) -> Result<Option<String>, &'static str> {
    const BROKEN: &str = "its dynamic section cannot be read";
    const PT_LOAD: u32 = 1;
    const PT_DYNAMIC: u32 = 2;
    const DT_STRTAB: u64 = 5;
    const DT_VERNEED: u64 = 0x6fff_fffe;
    // The ident: the magic number, 64 bits, little endian
    if !library.starts_with(b"\x7fELF\x02\x01") {
        return Err("it is not a 64-bit shared library of Linux");
    }
    let bytes = |at: usize, len: usize| library.get(at..at.checked_add(len)?);
    let u16_at = |at: usize| Some(u16::from_le_bytes(bytes(at, 2)?.try_into().ok()?));
    let u32_at = |at: usize| Some(u32::from_le_bytes(bytes(at, 4)?.try_into().ok()?));
    let u64_at = |at: usize| Some(u64::from_le_bytes(bytes(at, 8)?.try_into().ok()?));
    let offset_at = |at: usize| usize::try_from(u64_at(at)?).ok();
    let read = || {
        let headers = offset_at(32)?;
        let (size, count) = (usize::from(u16_at(54)?), usize::from(u16_at(56)?));
        // Of each segment: its kind, its offset in the file, its address and its size in the file
        let mut segments = Vec::with_capacity(count);
        for i in 0..count {
            let at = headers.checked_add(i * size)?;
            segments.push((
                u32_at(at)?,
                offset_at(at.checked_add(8)?)?,
                offset_at(at.checked_add(16)?)?,
                offset_at(at.checked_add(32)?)?,
            ));
        }
        let in_file = |address: usize| {
            segments
                .iter()
                .filter(|s| s.0 == PT_LOAD)
                .find_map(|&(_, offset, start, len)| {
                    let into = address.checked_sub(start).filter(|&i| i < len)?;
                    offset.checked_add(into)
                })
        };
        let Some(&(_, dynamic, _, len)) = segments.iter().find(|s| s.0 == PT_DYNAMIC) else {
            return Some(None);
        };
        // The size is as the file says it: the table does not reach past the end of the file
        let len = len.min(library.len().saturating_sub(dynamic));
        let entry = |tag: u64| {
            (0..len / 16)
                .map_while(|i| dynamic.checked_add(i * 16))
                .find(|&at| u64_at(at) == Some(tag))
                .and_then(|at| offset_at(at.checked_add(8)?))
        };
        let Some(needs) = entry(DT_VERNEED) else {
            return Some(None);
        };
        let strings = in_file(entry(DT_STRTAB)?)?;
        let mut newest: Option<Vec<u32>> = None;
        let mut need = in_file(needs)?;
        // Each file it takes symbols of, and the versions it asks of the file. Every step goes
        // forward, so that a broken chain ends at the end of the file
        loop {
            let versions = u16_at(need.checked_add(2)?)?;
            let mut version = need.checked_add(u32_at(need.checked_add(8)?)? as usize)?;
            for _ in 0..versions {
                let name = strings.checked_add(u32_at(version.checked_add(8)?)? as usize)?;
                let name = library.get(name..)?;
                let name = &name[..name.iter().position(|&b| b == 0)?];
                // Not a name that is no version (`GLIBC_PRIVATE`), but for the one that stands for
                // the packed relocations, which glibc reads since 2.36
                let numbers = std::str::from_utf8(name)
                    .ok()
                    .and_then(|n| n.strip_prefix("GLIBC_"))
                    .map(|n| if n == "ABI_DT_RELR" { "2.36" } else { n })
                    .and_then(|n| {
                        n.split('.')
                            .map(|p| p.parse().ok())
                            .collect::<Option<Vec<u32>>>()
                    });
                newest = newest.max(numbers);
                match u32_at(version.checked_add(12)?)? {
                    0 => break,
                    next => version = version.checked_add(next as usize)?,
                }
            }
            match u32_at(need.checked_add(12)?)? {
                0 => break,
                next => need = need.checked_add(next as usize)?,
            }
        }
        Some(newest)
    };
    let newest = read().ok_or(BROKEN)?;
    Ok(newest.map(|v| v.iter().map(u32::to_string).collect::<Vec<_>>().join(".")))
}

#[cfg(test)]
mod tests {
    use super::needed_glibc;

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
                Some("2.34"),
            ),
            (&["GLIBC_2.9", "GLIBC_2.17", "GLIBC_PRIVATE"], Some("2.17")),
            (&["GLIBC_2.4", "GLIBC_ABI_DT_RELR"], Some("2.36")),
            (&["GCC_3.0"], None),
        ] {
            let found = needed_glibc(&library(versions));
            assert_eq!(found, Ok(newest.map(str::to_string)), "{versions:?}");
        }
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
            assert_ne!(
                needed_glibc(&whole[..len]),
                Ok(Some("2.34".to_string())),
                "{len}"
            );
        }
    }
}
