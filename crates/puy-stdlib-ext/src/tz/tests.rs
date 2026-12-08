// The expected values come from the IANA data (checked with `zdump -v` on the zic output that
// scripts/tzdata.py packs), written as Unix seconds with the UTC time beside them.

use super::*;

fn zone(name: &str) -> Zone {
    Zone::named(name).unwrap_or_else(|| panic!("{name} is bundled"))
}

/// `(offset, is_dst, abbreviation)` of the zone at `time`.
fn at(zone: &Zone, time: i64) -> (i32, bool, &str) {
    let t = zone.local_type_at(time);
    (t.utc_offset, t.is_dst, t.abbreviation.as_str())
}

fn check(name: &str, cases: &[(i64, (i32, bool, &str))]) {
    let zone = zone(name);
    for &(time, want) in cases {
        assert_eq!(at(&zone, time), want, "{name} at {time}");
    }
}

/// The instants of a local time, as plain values.
fn local(zone: &Zone, local: i64) -> String {
    match zone.local_to_utc(local) {
        LocalResult::Unique(time, t) => format!("unique {time} {}", t.abbreviation),
        LocalResult::Ambiguous((a, ta), (b, tb)) => {
            format!("ambiguous {a} {} {b} {}", ta.abbreviation, tb.abbreviation)
        }
        LocalResult::Gap {
            transition,
            before,
            after,
        } => {
            format!(
                "gap {transition} {} {}",
                before.abbreviation, after.abbreviation
            )
        }
    }
}

// The bundled data is the version scripts/tzdata.py was run with, holds every zone and link
// of the main files, and every one of its zones reads back.
#[test]
fn bundled_data_reads_back() {
    assert_eq!(data_version(), "2026e");
    assert_eq!(names().len(), 598);
    let all: Vec<&str> = names().collect();
    assert!(all.is_sorted(), "names are sorted");
    for name in [
        "Asia/Tokyo",
        "Japan",
        "US/Eastern",
        "Etc/UTC",
        "UTC",
        "Factory",
    ] {
        assert!(all.contains(&name), "{name}");
    }
    for name in names() {
        assert!(Zone::named(name).is_some(), "{name}");
    }
}

// Names are case-sensitive, and a name that is not in the data is not found.
#[test]
fn unknown_names_are_not_found() {
    for name in ["asia/tokyo", "Asia/Tokio", "", "Asia/", "/Asia/Tokyo"] {
        assert!(Zone::named(name).is_none(), "{name:?}");
    }
}

// A link is the same zone as its target.
#[test]
fn links_share_their_zone() {
    assert_eq!(zone("Japan"), zone("Asia/Tokyo"));
    assert_eq!(zone("US/Eastern"), zone("America/New_York"));
}

// The transitions of the table, before 1970: local mean time, then standard time, and Tokyo's
// daylight saving time of 1948.
#[test]
fn history_before_1970() {
    check(
        "America/New_York",
        &[
            (-2717650801, (-17762, false, "LMT")), // 1883-11-18T16:59:59Z
            (-2717650800, (-18000, false, "EST")), // 1883-11-18T17:00:00Z
        ],
    );
    check(
        "Asia/Tokyo",
        &[
            (i64::MIN, (33539, false, "LMT")),
            (-2587712401, (33539, false, "LMT")), // 1887-12-31T14:59:59Z
            (-2587712400, (32400, false, "JST")), // 1887-12-31T15:00:00Z
            (-683802001, (32400, false, "JST")),  // 1948-05-01T14:59:59Z
            (-683802000, (36000, true, "JDT")),   // 1948-05-01T15:00:00Z
            (1796094000, (32400, false, "JST")),  // 2026-12-01T03:00:00Z
            (i64::MAX, (32400, false, "JST")),
        ],
    );
}

// The POSIX rule after the last transition, around the changes of 2026 and of 2050 (after
// 2037, where 32-bit data would end).
#[test]
fn rules_after_the_last_transition() {
    check(
        "America/New_York",
        &[
            (1772953199, (-18000, false, "EST")), // 2026-03-08T06:59:59Z
            (1772953200, (-14400, true, "EDT")),  // 2026-03-08T07:00:00Z
            (1793512799, (-14400, true, "EDT")),  // 2026-11-01T05:59:59Z
            (1793512800, (-18000, false, "EST")), // 2026-11-01T06:00:00Z
            (2530767599, (-18000, false, "EST")), // 2050-03-13T06:59:59Z
            (2530767600, (-14400, true, "EDT")),  // 2050-03-13T07:00:00Z
        ],
    );
    check(
        "Europe/London",
        &[
            (1774745999, (0, false, "GMT")),   // 2026-03-29T00:59:59Z
            (1774746000, (3600, true, "BST")), // 2026-03-29T01:00:00Z
            (4102444800, (0, false, "GMT")),   // 2100-01-01T00:00:00Z
            (4118083200, (3600, true, "BST")), // 2100-07-01T00:00:00Z
        ],
    );
}

// Southern hemisphere: daylight saving time spans the turn of the year, and Lord Howe Island
// changes by 30 minutes.
#[test]
fn southern_hemisphere_rules() {
    check(
        "Australia/Sydney",
        &[
            (1768478400, (39600, true, "AEDT")),  // 2026-01-15T12:00:00Z
            (1781524800, (36000, false, "AEST")), // 2026-06-15T12:00:00Z
        ],
    );
    check(
        "Australia/Lord_Howe",
        &[
            (1775314799, (39600, true, "+11")),    // 2026-04-04T14:59:59Z
            (1775314800, (37800, false, "+1030")), // 2026-04-04T15:00:00Z
            (2532524399, (39600, true, "+11")),    // 2050-04-02T14:59:59Z
            (2532524400, (37800, false, "+1030")), // 2050-04-02T15:00:00Z
        ],
    );
}

// Dublin's standard time is summer time (IST) and its winter time is the daylight saving
// time with a negative save (GMT, is_dst true).
#[test]
fn negative_daylight_saving_time() {
    check(
        "Europe/Dublin",
        &[
            (1768478400, (0, true, "GMT")),     // 2026-01-15T12:00:00Z
            (1774745999, (0, true, "GMT")),     // 2026-03-29T00:59:59Z
            (1774746000, (3600, false, "IST")), // 2026-03-29T01:00:00Z
        ],
    );
}

// Nuuk's rule changes at negative local times (-1:00 and 0:00 of the previous day's clock).
#[test]
fn rule_times_before_midnight() {
    check(
        "America/Nuuk",
        &[
            (1774745999, (-7200, false, "-02")), // 2026-03-29T00:59:59Z
            (1774746000, (-3600, true, "-01")),  // 2026-03-29T01:00:00Z
        ],
    );
}

// Zones without rules: UTC and the fixed offsets of `etcetera`.
#[test]
fn fixed_offsets() {
    check(
        "Etc/UTC",
        &[(0, (0, false, "UTC")), (4118083200, (0, false, "UTC"))],
    );
    check("Etc/GMT+5", &[(1781524800, (-18000, false, "-05"))]);
    check("Asia/Kolkata", &[(1781524800, (19800, false, "IST"))]);
}

// Local times: one instant, two at the end of daylight saving time (earlier first), none in
// the gap at its start (with the transition and the types on each side).
#[test]
fn local_times_have_zero_to_two_instants() {
    let new_york = zone("America/New_York");
    // 2026-06-15 17:00 local is 21:00Z.
    assert_eq!(
        local(&new_york, 1781557200 - 4 * 3600),
        "unique 1781557200 EDT"
    );
    // 2026-03-08 02:30 local is skipped by the change at 07:00Z.
    assert_eq!(local(&new_york, 1772937000), "gap 1772953200 EST EDT");
    // 2026-11-01 01:30 local is 05:30Z (EDT) and 06:30Z (EST).
    assert_eq!(
        local(&new_york, 1793496600),
        "ambiguous 1793511000 EDT 1793514600 EST"
    );

    let lord_howe = zone("Australia/Lord_Howe");
    // 2026-04-05 01:45 local is 14:45Z (+11) and 15:15Z (+1030).
    assert_eq!(
        local(&lord_howe, 1775353500),
        "ambiguous 1775313900 +11 1775315700 +1030"
    );

    let nuuk = zone("America/Nuuk");
    // 2026-03-28 23:30 local is skipped by the change at 2026-03-29T01:00Z.
    assert_eq!(local(&nuuk, 1774740600), "gap 1774746000 -02 -01");
    // 2026-10-24 23:30 local is 00:30Z (-01) and 01:30Z (-02) of 2026-10-25.
    assert_eq!(
        local(&nuuk, 1792884600),
        "ambiguous 1792888200 -01 1792891800 -02"
    );

    let tokyo = zone("Asia/Tokyo");
    // 2026-12-01 12:00 local is 03:00Z.
    assert_eq!(local(&tokyo, 1796126400), "unique 1796094000 JST");
}

// A `TZ` string alone: a fixed offset, quoted names, and a rule.
#[test]
fn posix_strings() {
    let jst = Zone::from_posix("JST-9").expect("valid");
    assert_eq!(at(&jst, 1796094000), (32400, false, "JST"));
    let india = Zone::from_posix("<+0530>-5:30").expect("valid");
    assert_eq!(at(&india, 0), (19800, false, "+0530"));
    let eastern = Zone::from_posix("EST5EDT,M3.2.0,M11.1.0").expect("valid");
    assert_eq!(at(&eastern, 1772953199), (-18000, false, "EST"));
    assert_eq!(at(&eastern, 1772953200), (-14400, true, "EDT"));
    assert_eq!(local(&eastern, 1772937000), "gap 1772953200 EST EDT");
}

// A daylight saving name with no rule takes the United States' rule, and the DST offset
// defaults to one hour ahead of standard time.
#[test]
fn posix_default_rule() {
    let eastern = Zone::from_posix("EST5EDT").expect("valid");
    assert_eq!(at(&eastern, 1772953199), (-18000, false, "EST"));
    assert_eq!(at(&eastern, 1772953200), (-14400, true, "EDT"));
    assert_eq!(at(&eastern, 1793512800), (-18000, false, "EST"));
}

// The `Jn` and `n` dates: J60 is March 1 in every year, 59 is February 29 in a leap year.
#[test]
fn posix_julian_dates() {
    // 2028 is a leap year: J60 is 2028-03-01, day 59 (from 0) is 2028-02-29.
    let julian = Zone::from_posix("AAA0BBB,J60/0,J300/0").expect("valid");
    assert_eq!(at(&julian, 1835481599).2, "AAA"); // 2028-02-29T23:59:59Z
    assert_eq!(at(&julian, 1835481600).2, "BBB"); // 2028-03-01T00:00:00Z
    let zero = Zone::from_posix("AAA0BBB,59/0,300/0").expect("valid");
    assert_eq!(at(&zero, 1835395199).2, "AAA"); // 2028-02-28T23:59:59Z
    assert_eq!(at(&zero, 1835395200).2, "BBB"); // 2028-02-29T00:00:00Z
}

// RFC 8536 3.3.1: a rule that starts at the year's first instant and ends after its last
// keeps daylight saving time all year.
#[test]
fn posix_daylight_saving_time_all_year() {
    let zone = Zone::from_posix("EST5EDT,0/0,J365/25").expect("valid");
    for time in [1768478400, 1781524800, 1798761600] {
        // 2026-01-15T12Z, 2026-06-15T12Z, 2027-01-01T00Z
        assert_eq!(at(&zone, time), (-14400, true, "EDT"), "{time}");
    }
}

// Malformed strings are refused, with the offset where reading stopped.
#[test]
fn posix_errors() {
    for (text, position) in [
        ("", 0),
        ("JS-9", 0),     // a name has 3 letters or more
        ("JST", 3),      // no offset
        ("JST-25", 4),   // offsets are at most 24 hours
        ("JST-9:60", 6), // minutes are below 60
        ("<+09-9", 6),   // an unclosed quoted name
        ("EST5EDT,M3.2.0", 14),
        ("EST5EDT,M13.2.0,M11.1.0", 9),
        ("EST5EDT,M3.6.0,M11.1.0", 11),
        ("EST5EDT,M3.2.7,M11.1.0", 13),
        ("EST5EDT,J0,J300", 9),
        ("EST5EDT,J60/168,J300", 12),
        ("EST5EDT,J366,J300", 9), // Jn is at most 365
        ("EST5EDT,366,J300", 8),  // n is at most 365
        ("EST5EDT,M0.2.0,M11.1.0", 9),
        ("EST5EDT,M3.0.0,M11.1.0", 11),
        ("JST-9 ", 5), // trailing bytes
    ] {
        assert_eq!(
            Zone::from_posix(text).map(|_| ()),
            Err(PosixTzError { position }),
            "{text:?}"
        );
    }
}

// The Windows names map to IANA names of the data (CLDR's territory 001).
#[test]
fn windows_names() {
    assert_eq!(windows_to_iana("Tokyo Standard Time"), Some("Asia/Tokyo"));
    assert_eq!(
        windows_to_iana("Eastern Standard Time"),
        Some("America/New_York")
    );
    assert_eq!(windows_to_iana("GMT Standard Time"), Some("Europe/London"));
    assert_eq!(windows_to_iana("UTC"), Some("Etc/UTC"));
    assert_eq!(windows_to_iana("tokyo standard time"), None);
    assert_eq!(windows_to_iana("Mars Standard Time"), None);
    for &(windows, iana) in tables::WINDOWS_ZONES {
        assert!(Zone::named(iana).is_some(), "{windows} -> {iana}");
    }
}

// The offset of standard time under daylight saving time is the nearest offset that is not
// (TTimeZone's DoGetOffsetsAndType gives it): from the transitions, from the POSIX rule after
// the last one, and ahead of daylight saving time behind it (Europe/Dublin's winter).
#[test]
fn standard_offsets() {
    let cases = [
        ("America/New_York", 1782907200, -18000), // 2026-07-01T12:00:00Z, EDT
        ("America/New_York", 4118227200, -18000), // 2100-07-01T00:00:00Z, the rule
        ("America/New_York", 1768478400, -18000), // 2026-01-15T12:00:00Z, EST
        ("Europe/Dublin", 1768478400, 3600),      // 2026-01-15T12:00:00Z, GMT (dst)
        ("Australia/Lord_Howe", 1768478400, 37800), // 2026-01-15T12:00:00Z, +11 (dst)
        ("Asia/Tokyo", 1768478400, 32400),
    ];
    for (name, time, want) in cases {
        assert_eq!(
            zone(name).standard_offset_at(time),
            want,
            "{name} at {time}"
        );
    }
    let rule = Zone::from_posix("EST5EDT,M3.2.0,M11.1.0").expect("a valid rule");
    assert_eq!(rule.standard_offset_at(1782907200), -18000);
}

/// The bytes of a TZif file: a header of `version` and its data block, with times of
/// `time_len` bytes. `types` are `(offset, is_dst, index into chars)`.
fn tzif_block(
    version: u8,
    time_len: usize,
    transitions: &[(i64, u8)],
    types: &[(i32, u8, u8)],
    chars: &[u8],
) -> Vec<u8> {
    let mut out = b"TZif".to_vec();
    out.push(version);
    out.extend([0; 15]);
    for count in [0, 0, 0, transitions.len(), types.len(), chars.len()] {
        out.extend(u32::try_from(count).unwrap().to_be_bytes());
    }
    for &(at, _) in transitions {
        if time_len == 4 {
            out.extend(i32::try_from(at).unwrap().to_be_bytes());
        } else {
            out.extend(at.to_be_bytes());
        }
    }
    out.extend(transitions.iter().map(|&(_, index)| index));
    for &(offset, is_dst, name) in types {
        out.extend(offset.to_be_bytes());
        out.extend([is_dst, name]);
    }
    out.extend(chars);
    out
}

/// Version 1: Japan's offset alone.
fn tzif_v1() -> Vec<u8> {
    tzif_block(0, 4, &[], &[(32400, 0, 0)], b"JST\0")
}

/// Version 2: two transitions (CET to CEST at 1000, back at 2000) and the rule of the EU after
/// them. Its version 1 block says UTC, which a reader of version 2 skips.
fn tzif_v2() -> Vec<u8> {
    let mut out = tzif_block(b'2', 4, &[], &[(0, 0, 0)], b"UTC\0");
    out.extend(tzif_block(
        b'2',
        8,
        &[(1000, 1), (2000, 0)],
        &[(3600, 0, 0), (7200, 1, 4)],
        b"CET\0CEST\0",
    ));
    out.extend(b"\nCET-1CEST,M3.5.0,M10.5.0/3\n");
    out
}

// A file of version 1 is its 32-bit data: one fixed offset.
#[test]
fn tzif_version_1() {
    let zone = tzif::read(&tzif_v1()).expect("a valid file");
    for time in [i64::MIN / 2, 0, 1_782_864_000] {
        assert_eq!(at(&zone, time), (32400, false, "JST"), "at {time}");
    }
}

// A file of version 2 is its 64-bit data and the POSIX rule of its footer after the last
// transition.
#[test]
fn tzif_version_2() {
    let zone = tzif::read(&tzif_v2()).expect("a valid file");
    let cases = [
        (999, (3600, false, "CET")),
        (1000, (7200, true, "CEST")),
        (1999, (7200, true, "CEST")),
        (2000, (3600, false, "CET")),
        (1_768_435_200, (3600, false, "CET")), // 2026-01-15T00:00:00Z, the rule
        (1_782_864_000, (7200, true, "CEST")), // 2026-07-01T00:00:00Z, the rule
    ];
    for (time, want) in cases {
        assert_eq!(at(&zone, time), want, "at {time}");
    }
    // Versions 3 and 4 are read the same way
    for version in *b"34" {
        let mut bytes = tzif_v2();
        bytes[4] = version;
        let second = bytes.windows(4).rposition(|w| w == b"TZif").unwrap();
        bytes[second + 4] = version;
        assert_eq!(tzif::read(&bytes), Some(zone.clone()), "version {version}");
    }
}

// Bytes that are not a TZif file are not read: too short, another magic, an unknown version,
// a version 2 file without its footer, or one whose footer is not a POSIX rule.
#[test]
fn tzif_malformed() {
    let v2 = tzif_v2();
    let mut magic = tzif_v1();
    magic[..4].copy_from_slice(b"TZiF");
    let mut version = tzif_v1();
    version[4] = b'5';
    let no_footer = v2[..v2.len() - b"\nCET-1CEST,M3.5.0,M10.5.0/3\n".len()].to_vec();
    let mut bad_rule = no_footer.clone();
    bad_rule.extend(b"\nnot a rule\n");
    let mut trailing = tzif_v1();
    trailing.push(0);
    let cases: [(&str, &[u8]); 8] = [
        ("empty", b""),
        ("short header", &tzif_v1()[..20]),
        ("short data", &tzif_v1()[..tzif_v1().len() - 1]),
        ("magic", &magic),
        ("version", &version),
        ("no footer", &no_footer),
        ("bad rule", &bad_rule),
        ("trailing bytes", &trailing),
    ];
    for (what, bytes) in cases {
        assert_eq!(tzif::read(bytes), None, "{what}");
    }
}

/// Files in memory, with the names asked for.
struct MemoryFiles {
    files: Vec<(&'static str, Vec<u8>)>,
    asked: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
}

impl ZoneFiles for MemoryFiles {
    fn read(&self, name: &str) -> Option<Vec<u8>> {
        self.asked.lock().unwrap().push(name.to_string());
        self.files
            .iter()
            .find(|(n, _)| *n == name)
            .map(|(_, bytes)| bytes.clone())
    }

    fn tzif_names(&self) -> Vec<String> {
        self.files
            .iter()
            .filter(|(_, bytes)| bytes.starts_with(b"TZif"))
            .map(|(name, _)| name.to_string())
            .collect()
    }
}

fn memory_directory() -> (
    directory::Directory,
    std::sync::Arc<std::sync::Mutex<Vec<String>>>,
) {
    let asked = std::sync::Arc::default();
    let files = MemoryFiles {
        files: vec![
            ("Test/Zone", tzif_v2()),
            ("Fixed", tzif_v1()),
            ("Broken", b"TZif".to_vec()),
            ("+VERSION", b"2099z\nmore\n".to_vec()),
        ],
        asked: std::sync::Arc::clone(&asked),
    };
    (directory::Directory::new(Box::new(files)), asked)
}

// A directory gives the zones of its files, and nothing else: a name it lacks is not found
// (not looked up in the bundled data), and a file that is not TZif is an invalid file.
#[test]
fn directory_zones() {
    let (dir, _) = memory_directory();
    let zone = dir.zone("Test/Zone").expect("a valid file");
    assert_eq!(at(&zone, 1500), (7200, true, "CEST"));
    assert_eq!(
        dir.zone("Fixed").map(|z| z.local_type_at(0).utc_offset),
        Ok(32400)
    );
    assert_eq!(dir.zone("Asia/Tokyo"), Err(LookupError::NotFound));
    assert_eq!(dir.zone("Broken"), Err(LookupError::InvalidFile));
    assert_eq!(dir.names(), ["Broken", "Fixed", "Test/Zone"]);
    assert_eq!(dir.version(), "2099z");
}

// Each name is read once, the first time it is looked up, found or not.
#[test]
fn directory_reads_each_name_once() {
    let (dir, asked) = memory_directory();
    for _ in 0..3 {
        assert!(dir.zone("Test/Zone").is_ok());
        assert_eq!(dir.zone("Nowhere"), Err(LookupError::NotFound));
    }
    assert_eq!(*asked.lock().unwrap(), ["Test/Zone", "Nowhere"]);
}

// A name that could leave the directory is not found without asking for its file.
#[test]
fn directory_does_not_open_names_outside() {
    let (dir, asked) = memory_directory();
    for name in [
        "../Fixed",
        "Test/../Fixed",
        "..",
        "/Fixed",
        "Test\\Zone",
        "Fixed\0",
        "",
    ] {
        assert_eq!(dir.zone(name), Err(LookupError::NotFound), "{name:?}");
    }
    assert!(asked.lock().unwrap().is_empty());
}

// Without +VERSION the version is empty.
#[test]
fn directory_without_version() {
    let files = MemoryFiles {
        files: vec![("Fixed", tzif_v1())],
        asked: std::sync::Arc::default(),
    };
    assert_eq!(directory::Directory::new(Box::new(files)).version(), "");
}
