//! Reading the packed data of `scripts/tzdata.py` (its docstring describes the format).

use std::ops::Range;
use std::sync::OnceLock;

use super::posix::PosixTz;
use super::{LocalType, Zone};
use crate::system_zlib::codec::Inflater;

static DEFLATED: &[u8] = include_bytes!("../../data/tzdata.bin.deflate");
const MAGIC: &[u8] = b"PUYTZ\x01";
/// A bound on the inflated size, far above the data's (about 110 KB).
const MAX_INFLATED: usize = 4 << 20;

/// The inflated data and where its names and zones start.
pub(super) struct Data {
    bytes: Vec<u8>,
    version: Range<usize>,
    /// The names, sorted by their bytes, with the index of their zone.
    names: Vec<(Range<usize>, usize)>,
    /// Where each zone starts in `bytes`.
    zones: Vec<usize>,
}

struct Reader<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl Reader<'_> {
    fn byte(&mut self) -> Option<u8> {
        let byte = *self.bytes.get(self.pos)?;
        self.pos += 1;
        Some(byte)
    }

    fn uint(&mut self) -> Option<u64> {
        let mut value: u64 = 0;
        for shift in (0..64).step_by(7) {
            let byte = self.byte()?;
            value |= u64::from(byte & 0x7f) << shift;
            if byte & 0x80 == 0 {
                return Some(value);
            }
        }
        None
    }

    fn sint(&mut self) -> Option<i64> {
        let value = self.uint()?;
        // Zigzag: 0, -1, 1, -2, ... are 0, 1, 2, 3, ...
        Some((value >> 1) as i64 ^ -((value & 1) as i64))
    }

    fn len(&mut self) -> Option<usize> {
        usize::try_from(self.uint()?).ok()
    }

    fn range(&mut self) -> Option<Range<usize>> {
        let len = self.len()?;
        let start = self.pos;
        let end = start
            .checked_add(len)
            .filter(|&end| end <= self.bytes.len())?;
        std::str::from_utf8(&self.bytes[start..end]).ok()?;
        self.pos = end;
        Some(start..end)
    }

    fn string(&mut self) -> Option<&str> {
        let range = self.range()?;
        std::str::from_utf8(&self.bytes[range]).ok()
    }

    fn zone(&mut self) -> Option<Zone> {
        let type_count = self.len()?;
        if !(1..=256).contains(&type_count) {
            return None;
        }
        let mut types = Vec::with_capacity(type_count);
        for _ in 0..type_count {
            let utc_offset = i32::try_from(self.sint()?).ok()?;
            let is_dst = match self.byte()? {
                0 => false,
                1 => true,
                _ => return None,
            };
            let abbreviation = self.string()?.to_owned();
            types.push(LocalType {
                utc_offset,
                is_dst,
                abbreviation,
            });
        }
        let count = self.len()?;
        let mut transitions = Vec::with_capacity(count.min(self.bytes.len()));
        if count > 0 {
            let mut at = self.sint()?;
            transitions.push(at);
            for _ in 1..count {
                let step = i64::try_from(self.uint()?).ok().filter(|&step| step > 0)?;
                at = at.checked_add(step)?;
                transitions.push(at);
            }
        }
        let end = self
            .pos
            .checked_add(count)
            .filter(|&end| end <= self.bytes.len())?;
        let type_indices = self.bytes[self.pos..end].to_vec();
        self.pos = end;
        if type_indices.iter().any(|&i| usize::from(i) >= type_count) {
            return None;
        }
        let rule = match self.string()? {
            "" => None,
            text => Some(PosixTz::parse(text).ok()?),
        };
        Some(Zone {
            types,
            transitions,
            type_indices,
            rule,
        })
    }
}

impl Data {
    /// The data, inflated and indexed the first time it is asked for.
    pub(super) fn get() -> &'static Data {
        static DATA: OnceLock<Data> = OnceLock::new();
        DATA.get_or_init(|| {
            Data::read(inflate(DEFLATED).expect("the bundled data inflates"))
                .expect("the bundled data is well-formed (checked by the tests)")
        })
    }

    fn read(bytes: Vec<u8>) -> Option<Data> {
        let mut reader = Reader {
            bytes: &bytes,
            pos: 0,
        };
        if !bytes.starts_with(MAGIC) {
            return None;
        }
        reader.pos = MAGIC.len();
        let version = reader.range()?;
        let zone_count = reader.len()?;
        let name_count = reader.len()?;
        let mut names = Vec::with_capacity(name_count.min(bytes.len()));
        for _ in 0..name_count {
            let name = reader.range()?;
            let zone = reader.len().filter(|&zone| zone < zone_count)?;
            names.push((name, zone));
        }
        if !names.is_sorted_by(|(a, _), (b, _)| bytes[a.clone()] < bytes[b.clone()]) {
            return None;
        }
        let mut zones = Vec::with_capacity(zone_count.min(bytes.len()));
        for _ in 0..zone_count {
            zones.push(reader.pos);
            reader.zone()?;
        }
        if reader.pos != bytes.len() {
            return None;
        }
        Some(Data {
            bytes,
            version,
            names,
            zones,
        })
    }

    fn text(&self, range: &Range<usize>) -> &str {
        std::str::from_utf8(&self.bytes[range.clone()]).expect("checked by `Reader::range`")
    }

    pub(super) fn version(&self) -> &str {
        self.text(&self.version)
    }

    pub(super) fn names(&self) -> impl ExactSizeIterator<Item = &str> {
        self.names.iter().map(|(name, _)| self.text(name))
    }

    pub(super) fn zone(&self, name: &str) -> Option<Zone> {
        let i = self
            .names
            .binary_search_by(|(other, _)| self.bytes[other.clone()].cmp(name.as_bytes()))
            .ok()?;
        let mut reader = Reader {
            bytes: &self.bytes,
            pos: self.zones[self.names[i].1],
        };
        Some(reader.zone().expect("every zone was read by `Data::read`"))
    }
}

/// Raw DEFLATE (RFC 1951) to bytes, with `System.ZLib`'s inflater.
fn inflate(input: &[u8]) -> Option<Vec<u8>> {
    let mut inflater = Inflater::new(32 * 1024);
    let mut output = Vec::new();
    let mut rest = input;
    while !inflater.is_done() {
        let chunk = inflater.pull(rest, 64 * 1024).ok()?;
        if chunk.consumed == 0 && chunk.bytes.is_empty() {
            return None;
        }
        rest = &rest[chunk.consumed..];
        output.extend_from_slice(&chunk.bytes);
        if output.len() > MAX_INFLATED {
            return None;
        }
    }
    Some(output)
}
