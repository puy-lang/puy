//! Reading a TZif file (RFC 8536), as the directory of `PUY_TZDATA` holds them
//! (`docs/design/apps.md` 4.3).
//!
//! Versions 1 to 4 are read. A file of version 2 or later is read from its second header on (the
//! 64-bit data and the footer, whose POSIX TZ string is the rule after the last transition); one
//! of version 1 from its 32-bit data alone. The leap-second records are skipped: Unix seconds do
//! not count leap seconds.

use super::posix::PosixTz;
use super::{LocalType, Zone};

/// The widest offset from UTC a type may have (RFC 8536 3.2: -89999..=93599 seconds), so that
/// a local time lies within `MAX_OFFSET` of its instant.
const OFFSETS: std::ops::RangeInclusive<i32> = -89_999..=93_599;

/// The counts of a header, in the order of RFC 8536 3.1.
struct Counts {
    isut: usize,
    isstd: usize,
    leap: usize,
    time: usize,
    types: usize,
    chars: usize,
}

struct Reader<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, len: usize) -> Option<&'a [u8]> {
        let end = self
            .pos
            .checked_add(len)
            .filter(|&e| e <= self.bytes.len())?;
        let taken = &self.bytes[self.pos..end];
        self.pos = end;
        Some(taken)
    }

    fn u32(&mut self) -> Option<u32> {
        let b = self.take(4)?;
        Some(u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
    }

    fn count(&mut self) -> Option<usize> {
        usize::try_from(self.u32()?).ok()
    }

    /// A header: the version byte and the counts.
    fn header(&mut self) -> Option<(u8, Counts)> {
        if self.take(4)? != b"TZif" {
            return None;
        }
        let version = self.take(1)?[0];
        if !matches!(version, 0 | b'2' | b'3' | b'4') {
            return None;
        }
        self.take(15)?;
        let counts = Counts {
            isut: self.count()?,
            isstd: self.count()?,
            leap: self.count()?,
            time: self.count()?,
            types: self.count()?,
            chars: self.count()?,
        };
        let valid = (1..=256).contains(&counts.types)
            && counts.chars != 0
            && (counts.isut == 0 || counts.isut == counts.types)
            && (counts.isstd == 0 || counts.isstd == counts.types);
        valid.then_some((version, counts))
    }

    /// The data block after a header, with times of `time_len` bytes (4 or 8).
    fn data(&mut self, counts: &Counts, time_len: usize) -> Option<Zone> {
        let times = self.take(counts.time.checked_mul(time_len)?)?;
        let transitions: Vec<i64> = times
            .chunks_exact(time_len)
            .map(|c| match *c {
                [a, b, c, d] => i64::from(i32::from_be_bytes([a, b, c, d])),
                [a, b, c, d, e, f, g, h] => i64::from_be_bytes([a, b, c, d, e, f, g, h]),
                _ => unreachable!("times are 4 or 8 bytes"),
            })
            .collect();
        if !transitions.is_sorted_by(|a, b| a < b) {
            return None;
        }
        let type_indices = self.take(counts.time)?.to_vec();
        if type_indices.iter().any(|&i| usize::from(i) >= counts.types) {
            return None;
        }
        let records = self.take(counts.types.checked_mul(6)?)?;
        let chars = self.take(counts.chars)?;
        let mut types = Vec::with_capacity(counts.types);
        for &[a, b, c, d, is_dst, name] in records.as_chunks::<6>().0 {
            let utc_offset = i32::from_be_bytes([a, b, c, d]);
            if !OFFSETS.contains(&utc_offset) {
                return None;
            }
            let is_dst = match is_dst {
                0 => false,
                1 => true,
                _ => return None,
            };
            let name = chars.get(usize::from(name)..)?;
            let end = name.iter().position(|&b| b == 0)?;
            let abbreviation = std::str::from_utf8(&name[..end]).ok()?.to_owned();
            types.push(LocalType {
                utc_offset,
                is_dst,
                abbreviation,
            });
        }
        // The leap seconds (a time and a count), then the standard/wall and UT/local indicators
        let leap_len = time_len + 4;
        self.take(counts.leap.checked_mul(leap_len)?)?;
        let indicators = self.take(counts.isstd)?.iter();
        let indicators = indicators.chain(self.take(counts.isut)?);
        if indicators.into_iter().any(|&b| b > 1) {
            return None;
        }
        Some(Zone {
            types,
            transitions,
            type_indices,
            rule: None,
        })
    }

    /// The footer of version 2 and later: a POSIX TZ string between two newlines, which ends
    /// the file. An empty string is no rule.
    fn footer(&mut self) -> Option<Option<PosixTz>> {
        let rest = &self.bytes[self.pos..];
        let text = rest.strip_prefix(b"\n")?.strip_suffix(b"\n")?;
        if text.contains(&b'\n') {
            return None;
        }
        self.pos = self.bytes.len();
        match std::str::from_utf8(text).ok()? {
            "" => Some(None),
            text => PosixTz::parse(text).ok().map(Some),
        }
    }
}

/// The zone of the bytes of a TZif file; `None` if they are not one.
pub(super) fn read(bytes: &[u8]) -> Option<Zone> {
    let mut reader = Reader { bytes, pos: 0 };
    let (version, counts) = reader.header()?;
    if version == 0 {
        let zone = reader.data(&counts, 4)?;
        return (reader.pos == bytes.len()).then_some(zone);
    }
    // Skip the 32-bit data of the first header, then read the 64-bit data and the footer
    reader.data(&counts, 4)?;
    let (second, counts) = reader.header()?;
    if second != version {
        return None;
    }
    let mut zone = reader.data(&counts, 8)?;
    zone.rule = reader.footer()?;
    Some(zone)
}
