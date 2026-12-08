//! The bundled IANA time zone data and the rules to evaluate it (`docs/design/apps.md` 4.3).
//!
//! The data (`data/tzdata.bin.deflate`, made by `scripts/tzdata.py`) is inflated once per
//! process, the first time a zone is looked up, and shared read-only by every isolate. A
//! [`Zone`] is a table of transitions followed by a POSIX TZ rule; [`Zone::from_posix`] makes
//! one from a `TZ` string alone (`JST-9`). Times are Unix seconds (UTC); local times are the
//! seconds of the same calendar fields read as if they were UTC.
//!
//! A runtime may name the zones from a directory of TZif files instead ([`use_directory`];
//! `PUY_TZDATA`). Like the rest of this crate, the module does no I/O: the runtimes and
//! `System.DateUtils` call it, and the runtime gives it the files of the directory.

mod data;
mod directory;
mod posix;
mod tables;
#[cfg(test)]
mod tests;
mod tzif;

use std::sync::OnceLock;

pub use directory::{LookupError, ZoneFiles};
pub use posix::PosixTzError;

/// The directory of `PUY_TZDATA`, once a runtime sets it.
static DIRECTORY: OnceLock<directory::Directory> = OnceLock::new();

/// Names the zones from the files of a directory of TZif files instead of the bundled data, for
/// the rest of the process (`PUY_TZDATA`; `docs/design/apps.md` 4.3). A name the directory lacks
/// is not looked up in the bundled data. Only the first call takes effect: `false` if the zones
/// were already named from another directory.
pub fn use_directory(files: Box<dyn ZoneFiles>) -> bool {
    let mut files = Some(files);
    DIRECTORY.get_or_init(|| directory::Directory::new(files.take().expect("taken once")));
    files.is_none()
}

use posix::PosixTz;

/// One kind of local time of a zone: its offset from UTC, whether it is daylight saving time,
/// and its abbreviation (`JST`, `+0530`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LocalType {
    /// Seconds east of UTC.
    pub utc_offset: i32,
    pub is_dst: bool,
    pub abbreviation: String,
}

/// The instants a local time stands for (`docs/design/apps.md` 4.6).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LocalResult<'a> {
    /// The local time happens once.
    Unique(i64, &'a LocalType),
    /// The local time happens twice (the clocks went back): the earlier and the later instant.
    Ambiguous((i64, &'a LocalType), (i64, &'a LocalType)),
    /// The local time is skipped (the clocks went forward) by the transition at `transition`,
    /// from `before` to `after`.
    Gap {
        transition: i64,
        before: &'a LocalType,
        after: &'a LocalType,
    },
}

/// A time zone: the local types before and after each transition, and the rule for the times
/// after the last one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Zone {
    /// Type 0 applies before the first transition (RFC 8536 3.2).
    types: Vec<LocalType>,
    transitions: Vec<i64>,
    /// The index into `types` that applies from each transition on.
    type_indices: Vec<u8>,
    rule: Option<PosixTz>,
}

/// More than the widest offset from UTC a local time can have (a POSIX TZ offset is at most
/// 24:59:59; tzdata's widest is +15:13:42).
const MAX_OFFSET: i64 = 26 * 3600;

impl Zone {
    /// A zone by its IANA name (`Asia/Tokyo`, or a link such as `Japan`): of the bundled data,
    /// or of the directory of [`use_directory`]. The names are case-sensitive.
    pub fn named(name: &str) -> Option<Zone> {
        Zone::lookup(name).ok()
    }

    /// [`Zone::named`], with why there is no zone: a file of the directory of [`use_directory`]
    /// that is not a TZif file is [`LookupError::InvalidFile`].
    pub fn lookup(name: &str) -> Result<Zone, LookupError> {
        match DIRECTORY.get() {
            Some(directory) => directory.zone(name),
            None => data::Data::get().zone(name).ok_or(LookupError::NotFound),
        }
    }

    /// A zone from a POSIX TZ string alone (`JST-9`, `EST5EDT,M3.2.0,M11.1.0`), as the `TZ`
    /// environment variable gives it. A string with a daylight saving name but no rule uses the
    /// rule of the United States (`M3.2.0,M11.1.0`).
    pub fn from_posix(text: &str) -> Result<Zone, PosixTzError> {
        let rule = PosixTz::parse(text)?;
        Ok(Zone {
            types: vec![rule.standard().clone()],
            transitions: Vec::new(),
            type_indices: Vec::new(),
            rule: Some(rule),
        })
    }

    /// The local type at the instant `time` (Unix seconds).
    pub fn local_type_at(&self, time: i64) -> &LocalType {
        match self.transitions.partition_point(|&at| at <= time) {
            0 if self.transitions.is_empty() => self
                .rule
                .as_ref()
                .map_or(&self.types[0], |rule| rule.local_type_at(time)),
            0 => &self.types[0],
            n if n == self.transitions.len() => match &self.rule {
                Some(rule) => rule.local_type_at(time),
                None => self.type_after(n - 1),
            },
            n => self.type_after(n - 1),
        }
    }

    /// The offset of standard time at the instant `time`: the offset of the local type there
    /// when it is not daylight saving time, else that of the nearest type that is not (before
    /// it, else after it, else the standard time of the rule). Daylight saving time can be
    /// behind it (Europe/Dublin's winter).
    pub fn standard_offset_at(&self, time: i64) -> i32 {
        let here = self.local_type_at(time);
        if !here.is_dst {
            return here.utc_offset;
        }
        let n = self.transitions.partition_point(|&at| at <= time);
        if n == self.transitions.len()
            && let Some(rule) = &self.rule
        {
            return rule.standard().utc_offset;
        }
        let before = (0..n)
            .rev()
            .map(|i| self.type_after(i))
            .chain(std::iter::once(&self.types[0]));
        let after = (n..self.transitions.len()).map(|i| self.type_after(i));
        before
            .chain(after)
            .chain(self.rule.as_ref().map(PosixTz::standard))
            .find(|t| !t.is_dst)
            .map_or(here.utc_offset, |t| t.utc_offset)
    }

    /// The instants whose local time in this zone is `local` (seconds of the local calendar
    /// fields read as UTC).
    pub fn local_to_utc(&self, local: i64) -> LocalResult<'_> {
        let from = local.saturating_sub(MAX_OFFSET);
        let to = local.saturating_add(MAX_OFFSET);
        // Every offset in effect at some instant of [from, to]: an instant whose local time is
        // `local` lies in that window.
        let mut offsets = vec![self.local_type_at(from).utc_offset];
        let mut changes = Vec::new();
        self.transitions_between(from, to, &mut changes);
        offsets.extend(changes.iter().map(|&(_, t)| t.utc_offset));
        offsets.sort_unstable();
        offsets.dedup();
        let mut found: Vec<(i64, &LocalType)> = offsets
            .into_iter()
            .filter_map(|offset| {
                let time = local.checked_sub(i64::from(offset))?;
                let local_type = self.local_type_at(time);
                (local_type.utc_offset == offset).then_some((time, local_type))
            })
            .collect();
        found.sort_by_key(|&(time, _)| time);
        match found.as_slice() {
            [] => {
                // The transition whose skipped local times hold `local`.
                let mut before = self.local_type_at(from);
                for &(at, after) in &changes {
                    let skipped = at.saturating_add(i64::from(before.utc_offset))
                        ..at.saturating_add(i64::from(after.utc_offset));
                    if skipped.contains(&local) {
                        return LocalResult::Gap {
                            transition: at,
                            before,
                            after,
                        };
                    }
                    before = after;
                }
                // Only at the ends of i64, where `local - offset` does not fit: saturate.
                let before = self.local_type_at(from);
                LocalResult::Unique(local.saturating_sub(i64::from(before.utc_offset)), before)
            }
            [one] => LocalResult::Unique(one.0, one.1),
            [first, .., last] => LocalResult::Ambiguous(*first, *last),
        }
    }

    fn type_after(&self, transition: usize) -> &LocalType {
        &self.types[usize::from(self.type_indices[transition])]
    }

    /// The transitions in `(from, to]` that change the local type, in order, with the type
    /// they change to.
    fn transitions_between<'a>(&'a self, from: i64, to: i64, out: &mut Vec<(i64, &'a LocalType)>) {
        let mut current = self.local_type_at(from);
        let start = self.transitions.partition_point(|&at| at <= from);
        for (i, &at) in self.transitions.iter().enumerate().skip(start) {
            if at > to {
                return;
            }
            let next = self.type_after(i);
            if next != current {
                out.push((at, next));
                current = next;
            }
        }
        if let Some(rule) = &self.rule {
            let from = self.transitions.last().map_or(from, |&last| last.max(from));
            for (at, next) in rule.transitions_between(from, to) {
                if next != current {
                    out.push((at, next));
                    current = next;
                }
            }
        }
    }
}

/// The zone of a host's current time zone ([`puy_ext::Clock::local_zone`]) in the bundled data:
/// a name the data has, or a POSIX rule. `None` when there is no such zone (a name the data
/// lacks, a rule that does not parse, or no name at all): the local time is then the OS's, or
/// UTC (`docs/design/apps.md` 4.4).
pub fn local_zone(zone: &puy_ext::LocalZone) -> Option<Zone> {
    match zone {
        puy_ext::LocalZone::Name(name) => Zone::named(name),
        puy_ext::LocalZone::Posix(rule) => Zone::from_posix(rule).ok(),
        puy_ext::LocalZone::Unknown => None,
    }
}

/// The version of the bundled data (`2026e`); with [`use_directory`], the first line of the
/// directory's `+VERSION`, or empty without it.
pub fn data_version() -> &'static str {
    match DIRECTORY.get() {
        Some(directory) => directory.version(),
        None => data::Data::get().version(),
    }
}

/// The names of the bundled zones and links, sorted by their bytes; with [`use_directory`], the
/// names of the directory's TZif files (outside `posix/` and `right/`).
pub fn names() -> std::vec::IntoIter<&'static str> {
    let names: Vec<&'static str> = match DIRECTORY.get() {
        Some(directory) => directory.names().iter().map(String::as_str).collect(),
        None => data::Data::get().names().collect(),
    };
    names.into_iter()
}

/// The IANA name of a Windows time zone name (`Tokyo Standard Time` → `Asia/Tokyo`), by CLDR's
/// mapping for territory `001` (`docs/design/apps.md` 4.4).
pub fn windows_to_iana(name: &str) -> Option<&'static str> {
    let table = tables::WINDOWS_ZONES;
    table
        .binary_search_by(|(windows, _)| windows.as_bytes().cmp(name.as_bytes()))
        .ok()
        .map(|i| table[i].1)
}
