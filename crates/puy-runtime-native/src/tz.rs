//! The current time zone (`Clock::local_zone`) and the offset of the local time from UTC
//! (`Clock::local_offset`; requirements §8.8, `docs/design/apps.md` 4.4).
//!
//! The zone is named once per process, the first time it is asked, in this order: `TZ`; on
//! Linux and macOS the target of the link `/etc/localtime` (then, on Linux, `/etc/timezone`);
//! on Windows the OS's time zone key name, mapped to its IANA name. A name the bundled data has,
//! or a POSIX rule, gives the offsets from the bundled data, the same on every target. Otherwise
//! the offsets are the OS's (`localtime_r`, the Windows API), and UTC where the OS cannot tell.
//! Changing `TZ` while the program runs is not followed.
//!
//! The WASI runtime re-exports this crate's `StdClock`, so WASI comes here too: it reads `TZ`
//! alone and has no offsets of its own (UTC).

use std::sync::OnceLock;

use puy_host::LocalZone;
use puy_stdlib_ext::tz::Zone;

/// The current time zone, as named, and its zone in the bundled data.
struct Local {
    name: LocalZone,
    zone: Option<Zone>,
}

fn local() -> &'static Local {
    static LOCAL: OnceLock<Local> = OnceLock::new();
    LOCAL.get_or_init(|| {
        let name = match std::env::var_os("TZ") {
            Some(value) => zone_from_tz(&value.to_string_lossy()),
            None => imp::os_zone(),
        };
        let zone = puy_stdlib_ext::tz::local_zone(&name);
        if zone.is_none() {
            imp::init();
        }
        Local { name, zone }
    })
}

/// The current time zone as named by `TZ` or the OS.
pub fn local_zone() -> LocalZone {
    local().name.clone()
}

/// The offset in seconds (east positive) of the local time at `utc_secs` seconds since the UNIX
/// epoch, or `None` when neither the bundled data nor the OS can tell.
pub fn local_offset(utc_secs: i64) -> Option<i32> {
    match &local().zone {
        Some(zone) => Some(zone.local_type_at(utc_secs).utc_offset),
        None => imp::os_offset(utc_secs),
    }
}

/// The zone a value of `TZ` names: empty is UTC (the POSIX custom); a path (`/…`, with or
/// without the colon) names the part after its last `zoneinfo/`; `:NAME` is an IANA name; a
/// name of the bundled data is that name; else a POSIX rule (`JST-9`) if it parses, else a name
/// the data lacks (the OS's offsets then).
fn zone_from_tz(value: &str) -> LocalZone {
    let utc = || LocalZone::Name("UTC".to_string());
    if value.is_empty() {
        return utc();
    }
    let (colon, name) = match value.strip_prefix(':') {
        Some(name) => (true, name),
        None => (false, value),
    };
    if name.is_empty() {
        return utc();
    }
    // A path to a TZif file, which the C library takes with or without the colon
    if name.starts_with('/') {
        return zone_from_path(name).map_or(LocalZone::Unknown, LocalZone::Name);
    }
    if colon {
        return LocalZone::Name(name.to_string());
    }
    if Zone::named(value).is_some() {
        return LocalZone::Name(value.to_string());
    }
    if Zone::from_posix(value).is_ok() {
        return LocalZone::Posix(value.to_string());
    }
    LocalZone::Name(value.to_string())
}

/// The IANA name in the path of a TZif file (`/usr/share/zoneinfo/Asia/Tokyo` → `Asia/Tokyo`):
/// the part after the last `zoneinfo/`, without the `posix/` or `right/` of the trees of the
/// same zones. `None` if the path has no such part.
fn zone_from_path(path: &str) -> Option<String> {
    const DIR: &str = "zoneinfo/";
    let name = &path[path.rfind(DIR)? + DIR.len()..];
    let name = name
        .strip_prefix("posix/")
        .or_else(|| name.strip_prefix("right/"))
        .unwrap_or(name);
    (!name.is_empty()).then(|| name.to_string())
}

/// The name in the contents of `/etc/timezone` (Debian and its derivatives): its first line.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn zone_from_etc_timezone(text: &str) -> Option<String> {
    let name = text.lines().next()?.trim();
    (!name.is_empty()).then(|| name.to_string())
}

/// The zone of a Windows time zone key name (`Tokyo Standard Time` → `Asia/Tokyo`, by CLDR's
/// mapping for territory `001`). A key the mapping lacks, or a zone whose daylight saving time
/// the user turned off (`dst_disabled`), is not named: the OS's offsets then follow the OS's
/// setting.
#[cfg_attr(not(windows), allow(dead_code))]
fn zone_from_windows(key_name: &str, dst_disabled: bool) -> LocalZone {
    match puy_stdlib_ext::tz::windows_to_iana(key_name) {
        Some(name) if !dst_disabled => LocalZone::Name(name.to_string()),
        _ => LocalZone::Unknown,
    }
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
mod imp {
    use std::ffi::{c_char, c_int, c_long};

    use puy_host::LocalZone;

    /// The target of `/etc/localtime`, then (Linux) `/etc/timezone`.
    pub fn os_zone() -> LocalZone {
        if let Ok(target) = std::fs::read_link("/etc/localtime")
            && let Some(name) = super::zone_from_path(&target.to_string_lossy())
        {
            return LocalZone::Name(name);
        }
        #[cfg(target_os = "linux")]
        if let Ok(text) = std::fs::read_to_string("/etc/timezone")
            && let Some(name) = super::zone_from_etc_timezone(&text)
        {
            return LocalZone::Name(name);
        }
        LocalZone::Unknown
    }

    /// `struct tm` of glibc, musl and macOS: nine `int`s, then `tm_gmtoff` and `tm_zone`.
    #[repr(C)]
    struct Tm {
        tm_sec: c_int,
        tm_min: c_int,
        tm_hour: c_int,
        tm_mday: c_int,
        tm_mon: c_int,
        tm_year: c_int,
        tm_wday: c_int,
        tm_yday: c_int,
        tm_isdst: c_int,
        tm_gmtoff: c_long,
        tm_zone: *const c_char,
    }

    unsafe extern "C" {
        /// Reads `TZ` (or the OS's setting when it is unset).
        fn tzset();
        /// The local time of `*time` (a `time_t`, which is a `long` on these targets) into
        /// `*result`; null when it cannot be represented.
        fn localtime_r(time: *const c_long, result: *mut Tm) -> *mut Tm;
    }

    /// Has the C library read the time zone, once, before [`os_offset`] is asked.
    pub fn init() {
        // SAFETY: `tzset` takes nothing. `TZ` is read by the C library; nothing in the runtime
        // changes the environment while it runs
        unsafe { tzset() }
    }

    pub fn os_offset(utc_secs: i64) -> Option<i32> {
        let time = c_long::try_from(utc_secs).ok()?;
        let mut tm = Tm {
            tm_sec: 0,
            tm_min: 0,
            tm_hour: 0,
            tm_mday: 0,
            tm_mon: 0,
            tm_year: 0,
            tm_wday: 0,
            tm_yday: 0,
            tm_isdst: 0,
            tm_gmtoff: 0,
            tm_zone: std::ptr::null(),
        };
        // SAFETY: `localtime_r` reads `time` and writes only `tm`, both valid for the call
        let r = unsafe { localtime_r(&time, &mut tm) };
        if r.is_null() {
            return None;
        }
        i32::try_from(tm.tm_gmtoff).ok()
    }
}

#[cfg(windows)]
mod imp {
    use puy_host::LocalZone;

    /// `FILETIME`: 100 ns since 1601-01-01 UTC.
    #[repr(C)]
    #[derive(Default)]
    struct FileTime {
        low: u32,
        high: u32,
    }

    /// `SYSTEMTIME`.
    #[repr(C)]
    #[derive(Default)]
    struct SystemTime {
        year: u16,
        month: u16,
        day_of_week: u16,
        day: u16,
        hour: u16,
        minute: u16,
        second: u16,
        milliseconds: u16,
    }

    /// `DYNAMIC_TIME_ZONE_INFORMATION`.
    #[repr(C)]
    struct DynamicTimeZoneInformation {
        bias: i32,
        standard_name: [u16; 32],
        standard_date: SystemTime,
        standard_bias: i32,
        daylight_name: [u16; 32],
        daylight_date: SystemTime,
        daylight_bias: i32,
        time_zone_key_name: [u16; 128],
        /// `BOOLEAN`: nonzero when the user turned daylight saving time off.
        dynamic_daylight_time_disabled: u8,
    }

    /// What `GetDynamicTimeZoneInformation` returns when it fails.
    const TIME_ZONE_ID_INVALID: u32 = u32::MAX;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn FileTimeToSystemTime(file_time: *const FileTime, system_time: *mut SystemTime) -> i32;
        fn SystemTimeToFileTime(system_time: *const SystemTime, file_time: *mut FileTime) -> i32;
        /// The local time of a UTC time in the time zone `zone` (null: the current one, with the
        /// daylight saving rules of that year).
        fn SystemTimeToTzSpecificLocalTime(
            zone: *const std::ffi::c_void,
            utc: *const SystemTime,
            local: *mut SystemTime,
        ) -> i32;
        fn GetDynamicTimeZoneInformation(info: *mut DynamicTimeZoneInformation) -> u32;
    }

    /// The IANA name of the OS's time zone key name.
    pub fn os_zone() -> LocalZone {
        let mut info = DynamicTimeZoneInformation {
            bias: 0,
            standard_name: [0; 32],
            standard_date: SystemTime::default(),
            standard_bias: 0,
            daylight_name: [0; 32],
            daylight_date: SystemTime::default(),
            daylight_bias: 0,
            time_zone_key_name: [0; 128],
            dynamic_daylight_time_disabled: 0,
        };
        // SAFETY: the call writes only `info`, valid for the call
        if unsafe { GetDynamicTimeZoneInformation(&mut info) } == TIME_ZONE_ID_INVALID {
            return LocalZone::Unknown;
        }
        let key = &info.time_zone_key_name;
        let len = key.iter().position(|&c| c == 0).unwrap_or(key.len());
        let name = String::from_utf16_lossy(&key[..len]);
        super::zone_from_windows(&name, info.dynamic_daylight_time_disabled != 0)
    }

    /// Nothing to read beforehand: each call asks the OS.
    pub fn init() {}

    /// Seconds from 1601-01-01 to 1970-01-01.
    const EPOCH_1601: i64 = 11_644_473_600;

    pub fn os_offset(utc_secs: i64) -> Option<i32> {
        let ticks = u64::try_from(utc_secs.checked_add(EPOCH_1601)?)
            .ok()?
            .checked_mul(10_000_000)?;
        let utc_file = FileTime {
            low: ticks as u32,
            high: (ticks >> 32) as u32,
        };
        let mut utc = SystemTime::default();
        let mut local = SystemTime::default();
        let mut local_file = FileTime::default();
        // SAFETY: each call reads and writes only the structures given, all valid for the call
        let ok = unsafe {
            FileTimeToSystemTime(&utc_file, &mut utc) != 0
                && SystemTimeToTzSpecificLocalTime(std::ptr::null(), &utc, &mut local) != 0
                && SystemTimeToFileTime(&local, &mut local_file) != 0
        };
        if !ok {
            return None;
        }
        let local_ticks = (u64::from(local_file.high) << 32) | u64::from(local_file.low);
        let diff = (local_ticks as i128 - ticks as i128) / 10_000_000;
        i32::try_from(diff).ok()
    }
}

#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
mod imp {
    use puy_host::LocalZone;

    /// Any other OS (WASI among them): `TZ` alone names the zone.
    pub fn os_zone() -> LocalZone {
        LocalZone::Unknown
    }

    pub fn init() {}

    /// No offsets of its own, so UTC.
    pub fn os_offset(_utc_secs: i64) -> Option<i32> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn name(s: &str) -> LocalZone {
        LocalZone::Name(s.to_string())
    }

    // Each form of `TZ` (docs/design/apps.md 4.4 (1)): an IANA name with or without the colon,
    // a POSIX rule, empty for UTC, a path, and a value that is neither.
    #[test]
    fn tz_forms() {
        let cases = [
            ("Asia/Tokyo", name("Asia/Tokyo")),
            (":Asia/Tokyo", name("Asia/Tokyo")),
            ("Japan", name("Japan")),
            ("UTC", name("UTC")),
            ("JST-9", LocalZone::Posix("JST-9".to_string())),
            (
                "EST5EDT,M3.2.0,M11.1.0",
                LocalZone::Posix("EST5EDT,M3.2.0,M11.1.0".to_string()),
            ),
            ("", name("UTC")),
            (":", name("UTC")),
            (":/usr/share/zoneinfo/Europe/Paris", name("Europe/Paris")),
            ("/usr/share/zoneinfo/Asia/Tokyo", name("Asia/Tokyo")),
            (":/tmp/somewhere", LocalZone::Unknown),
            ("/tmp/somewhere", LocalZone::Unknown),
            (":Not/AZone", name("Not/AZone")),
            ("Not/AZone", name("Not/AZone")),
            ("!!!", name("!!!")),
        ];
        for (value, want) in cases {
            assert_eq!(zone_from_tz(value), want, "TZ={value:?}");
        }
    }

    // A name the bundled data lacks gives no zone, so that the offsets fall back to the OS's;
    // a name it has and a POSIX rule give one.
    #[test]
    fn tz_zone_in_bundled_data() {
        let zone = |v: &str| puy_stdlib_ext::tz::local_zone(&zone_from_tz(v));
        assert_eq!(
            zone("Asia/Tokyo").map(|z| z.local_type_at(0).utc_offset),
            Some(9 * 3600)
        );
        assert_eq!(
            zone("JST-9").map(|z| z.local_type_at(0).utc_offset),
            Some(9 * 3600)
        );
        assert_eq!(zone("").map(|z| z.local_type_at(0).utc_offset), Some(0));
        assert!(zone("Not/AZone").is_none());
        assert!(zone("!!!").is_none());
    }

    // The name in the target of /etc/localtime (docs/design/apps.md 4.4 (2)), on Linux, macOS
    // and NixOS, relative or absolute, and through the posix/ and right/ trees.
    #[test]
    fn localtime_link_targets() {
        let cases = [
            ("/usr/share/zoneinfo/Asia/Tokyo", Some("Asia/Tokyo")),
            (
                "../usr/share/zoneinfo/America/New_York",
                Some("America/New_York"),
            ),
            (
                "/var/db/timezone/zoneinfo/Europe/Berlin",
                Some("Europe/Berlin"),
            ),
            ("/etc/zoneinfo/UTC", Some("UTC")),
            ("/usr/share/zoneinfo/posix/Asia/Tokyo", Some("Asia/Tokyo")),
            ("/usr/share/zoneinfo/right/Asia/Tokyo", Some("Asia/Tokyo")),
            ("/usr/share/zoneinfo/", None),
            ("/etc/localtime.real", None),
        ];
        for (path, want) in cases {
            assert_eq!(zone_from_path(path).as_deref(), want, "{path}");
        }
    }

    // The first line of /etc/timezone, without the blanks around it.
    #[test]
    fn etc_timezone_contents() {
        let cases = [
            ("Asia/Tokyo\n", Some("Asia/Tokyo")),
            ("  Europe/Paris  \r\n# comment\n", Some("Europe/Paris")),
            ("\n", None),
            ("", None),
        ];
        for (text, want) in cases {
            assert_eq!(zone_from_etc_timezone(text).as_deref(), want, "{text:?}");
        }
    }

    // A Windows key name becomes the IANA name of territory 001 (docs/design/apps.md 4.4 (3));
    // an unknown key, or daylight saving time turned off, leaves the zone to the OS.
    #[test]
    fn windows_key_names() {
        assert_eq!(
            zone_from_windows("Tokyo Standard Time", false),
            name("Asia/Tokyo")
        );
        assert_eq!(
            zone_from_windows("Eastern Standard Time", false),
            name("America/New_York")
        );
        assert_eq!(zone_from_windows("UTC", false), name("Etc/UTC"));
        assert_eq!(
            zone_from_windows("Eastern Standard Time", true),
            LocalZone::Unknown
        );
        assert_eq!(
            zone_from_windows("No Such Standard Time", false),
            LocalZone::Unknown
        );
    }

    // The OS's offsets, used when the zone is not in the bundled data, follow `TZ` with daylight
    // saving time at the instant asked: a rule in the POSIX form needs no time zone database on
    // the machine.
    #[cfg(target_os = "linux")]
    #[test]
    fn os_offset_follows_tz() {
        // SAFETY: the only test of this crate that touches the environment
        unsafe { std::env::set_var("TZ", "XST-9") };
        imp::init();
        assert_eq!(imp::os_offset(1_700_000_000), Some(9 * 3600));
        unsafe { std::env::set_var("TZ", "EST5EDT,M3.2.0,M11.1.0") };
        imp::init();
        // 2026-01-15 (standard time) and 2026-07-15 (daylight saving time)
        assert_eq!(imp::os_offset(1_768_478_400), Some(-5 * 3600));
        assert_eq!(imp::os_offset(1_784_116_800), Some(-4 * 3600));
    }
}
