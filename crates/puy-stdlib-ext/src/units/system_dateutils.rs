//! The Rust part of `System.DateUtils`: the unit `System.DateUtils.Native`, which gives the
//! Pascal unit's `TTimeZone` the zones of the bundled time zone data (`crate::tz`;
//! `docs/spec/stdlib/System.DateUtils/README.md`, `docs/design/apps.md` 4.3 and 4.5).
//!
//! Times cross as whole seconds: Unix seconds for an instant, and for a local time the seconds
//! of its calendar fields read as if they were UTC. Every offset of the data is a whole number
//! of seconds, so the Pascal unit passes the second a millisecond lies in.

#[puy_ext::pascal_module(unit = "System.DateUtils.Native")]
pub mod native {
    use puy_ext::prelude::*;

    use crate::tz::{LocalResult, LookupError, Zone};

    /// What `TTimeZone.DoGetOffsetsAndType` gives for a local time (`docs/spec/stdlib/
    /// System.DateUtils/README.md` 7): the offset of standard time, what daylight saving time
    /// adds to it (seconds), and the kind (0 standard, 1 daylight, 2 ambiguous, 3 invalid, as
    /// `TLocalTimeType`).
    #[pascal_record(name = "TTzOffsets")]
    pub struct TzOffsets {
        pub offset: i64,
        pub dst_save: i64,
        pub kind: u8,
    }

    /// The current time zone of the host, as `TTimeZone.Local` takes it: `kind` 0 is a zone
    /// of the bundled data named `text`, 1 a POSIX TZ rule `text`, 2 no such zone but the
    /// host's offsets, 3 not even those (UTC).
    #[pascal_record(name = "TTzLocalZone")]
    pub struct TzLocalZone {
        pub kind: u8,
        pub text: String,
    }

    /// A zone of the bundled data, or of a POSIX TZ rule.
    #[pascal_class(name = "TTzZone")]
    pub struct TzZone {
        zone: Zone,
    }

    #[pascal_methods]
    impl TzZone {
        /// The zone named `name` (case-sensitive; of the bundled data or of the directory of
        /// `PUY_TZDATA`); `EArgumentException` when there is none (the Pascal unit asks
        /// `ZoneExists` first).
        #[pascal_constructor]
        pub fn new(name: &str) -> Result<Self, PasError> {
            Zone::named(name)
                .map(|zone| TzZone { zone })
                .ok_or_else(|| PasError::argument(format!("no time zone is named '{name}'")))
        }

        /// The zone of a POSIX TZ rule (`JST-9`).
        #[pascal_constructor]
        pub fn from_posix(rule: &str) -> Result<Self, PasError> {
            Zone::from_posix(rule)
                .map(|zone| TzZone { zone })
                .map_err(|_| PasError::argument(format!("'{rule}' is not a POSIX TZ rule")))
        }

        /// The offsets and the kind of the local time `local`. A time that happens twice
        /// has the smaller offset as standard time and the difference as daylight saving time
        /// (the earlier instant is the "daylight" one); a skipped time has the offset before
        /// the transition and the difference to the one after it.
        pub fn offsets(&self, local: i64) -> TzOffsets {
            match self.zone.local_to_utc(local) {
                LocalResult::Unique(time, t) => {
                    let standard = self.zone.standard_offset_at(time);
                    TzOffsets {
                        offset: i64::from(standard),
                        dst_save: i64::from(t.utc_offset) - i64::from(standard),
                        kind: if t.is_dst { 1 } else { 0 },
                    }
                }
                LocalResult::Ambiguous((_, earlier), (_, later)) => TzOffsets {
                    offset: i64::from(later.utc_offset),
                    dst_save: i64::from(earlier.utc_offset) - i64::from(later.utc_offset),
                    kind: 2,
                },
                LocalResult::Gap { before, after, .. } => TzOffsets {
                    offset: i64::from(before.utc_offset),
                    dst_save: i64::from(after.utc_offset) - i64::from(before.utc_offset),
                    kind: 3,
                },
            }
        }

        /// The offset from UTC (seconds) at the instant `time` (Unix seconds).
        pub fn offset_at(&self, time: i64) -> i64 {
            i64::from(self.zone.local_type_at(time).utc_offset)
        }

        /// The abbreviation of the data at the local time `local` (`EST`): of the earlier
        /// instant of a time that happens twice when `force_daylight`, else of the later one;
        /// of the type after the transition for a skipped time.
        pub fn abbreviation(&self, local: i64, force_daylight: bool) -> String {
            match self.zone.local_to_utc(local) {
                LocalResult::Unique(_, t) => t.abbreviation.clone(),
                LocalResult::Ambiguous((_, earlier), (_, later)) => {
                    if force_daylight { earlier } else { later }.abbreviation.clone()
                }
                LocalResult::Gap { after, .. } => after.abbreviation.clone(),
            }
        }
    }

    /// Whether there is a zone or a link named `name` (case-sensitive): in the bundled data, or a
    /// TZif file in the directory of `PUY_TZDATA`.
    #[pascal_function]
    pub fn zone_exists(name: &str) -> bool {
        Zone::named(name).is_some()
    }

    /// The message of `ETimeZoneNotFound` when the zone named `name` is a file of the directory
    /// of `PUY_TZDATA` that is not a TZif file, else an empty string (`docs/spec/stdlib/
    /// System.DateUtils/README.md` 7.6). Names the Pascal unit keeps for itself (`#…`) are not
    /// looked up.
    #[pascal_function]
    pub fn zone_invalid_message(name: &str) -> String {
        if name.is_empty() || name.starts_with('#') {
            return String::new();
        }
        match Zone::lookup(name) {
            Err(LookupError::InvalidFile) => {
                format!("time zone `{name}` in PUY_TZDATA is not a valid TZif file")
            }
            _ => String::new(),
        }
    }

    /// The name of the zones (of the bundled data, or of the directory of `PUY_TZDATA`) that is
    /// `name` but for the case of ASCII letters, or an empty string (for the message of
    /// `ETimeZoneNotFound`).
    #[pascal_function]
    pub fn zone_suggestion(name: &str) -> String {
        crate::tz::names()
            .find(|n| n.eq_ignore_ascii_case(name))
            .unwrap_or_default()
            .to_string()
    }

    /// The names of the bundled zones and links, or of the TZif files of the directory of
    /// `PUY_TZDATA`, sorted by their bytes.
    #[pascal_function]
    pub fn zone_names() -> Vec<String> {
        crate::tz::names().map(str::to_string).collect()
    }

    /// The version of the bundled data (`2026e`), or the first line of `+VERSION` in the
    /// directory of `PUY_TZDATA` (empty without it).
    #[pascal_function]
    pub fn data_version() -> String {
        crate::tz::data_version().to_string()
    }

    /// The host's current time zone (`docs/design/apps.md` 4.4). Without a clock it is UTC.
    #[pascal_function]
    pub fn local_zone(ctx: &mut CallCtx<'_>) -> TzLocalZone {
        let Some(clock) = ctx.host().clock.as_mut() else {
            return TzLocalZone {
                kind: 3,
                text: String::new(),
            };
        };
        let named = clock.local_zone().unwrap_or(puy_ext::LocalZone::Unknown);
        match named {
            puy_ext::LocalZone::Name(name) if Zone::named(&name).is_some() => TzLocalZone {
                kind: 0,
                text: name,
            },
            puy_ext::LocalZone::Posix(rule) if Zone::from_posix(&rule).is_ok() => TzLocalZone {
                kind: 1,
                text: rule,
            },
            _ => {
                let kind = match clock.local_offset(0) {
                    Ok(Some(_)) => 2,
                    _ => 3,
                };
                TzLocalZone {
                    kind,
                    text: String::new(),
                }
            }
        }
    }
}
