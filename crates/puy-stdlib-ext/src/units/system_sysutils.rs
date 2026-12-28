//! The Rust parts of `System.SysUtils`: the unit `System.SysUtils.Native`, which the Pascal unit
//! uses in its `implementation` part (`docs/design/stdlib.md` 3.1; specification:
//! `docs/spec/stdlib/System.SysUtils/TEncoding.md`).
//!
//! - The cores of `TEncoding`'s conversions between `string` and `TBytes`: the strings are
//!   borrowed as the VM holds them (`PasStr`) and the bytes are given back as the `TBytes`
//!   block itself (`Vec<u8>`). The checks of the arguments and the API's shape are Pascal's; a
//!   range that does not fit the array is an error here too rather than a panic.
//! - The calls of the host for the files, the working directory and `TOSVersion`
//!   (`docs/spec/stdlib/System.SysUtils/Files.md`, `TOSVersion.md`): each is one call of the
//!   isolate's `HostSet` (`docs/design/stdlib.md` 3.1). A missing capability is the exception of
//!   its absence (`ENotSupportedException` with its `ErrorKind`); the other failures are given
//!   back as `False` to the Pascal functions, which return them as Delphi's do.
//! - The core of the dates and times of `System.SysUtils`, `System.DateUtils` and `Puy.Time`
//!   (`docs/spec/stdlib/System.SysUtils/DateTime.md`): a `TDateTime` to and from the
//!   milliseconds since 1899-12-30, those milliseconds to the parts of the date and the time, a
//!   date to its days, and the text of `FormatDateTime` and `DateTimeToStr`. The three units
//!   share these, so that a value is rounded and split in one way. `millis_of_date_time` is the
//!   only check of the range (years 1 to 9999); the exceptions and their text are Pascal's. The
//!   other functions are called with values in the range only (and give some value, never a
//!   panic, for others).

#[puy_ext::pascal_module(unit = "System.SysUtils.Native")]
pub mod native {
    use std::future::Future;

    use puy_ext::prelude::*;
    use puy_ext::{HostError, HostFuture};

    /// The work of a call of the file system: `Ok(false)` if the host failed, the exception of
    /// the file system's absence at once.
    async fn succeeds<T: 'static>(call: Result<HostFuture<T>, HostError>) -> Result<bool, PasError> {
        match call {
            Ok(f) => Ok(f.await.is_ok()),
            Err(e) => Err(PasError::from(e)),
        }
    }

    /// What `Path` names (`Fs.metadata`): 0 nothing (or a path the host cannot read), 1 a file,
    /// 2 a directory, 3 a symbolic link (only without `FollowLink`), 4 anything else.
    #[pascal_function(cancel = "complete")]
    pub fn path_kind(
        ctx: &mut CallCtx<'_>,
        path: &str,
        follow_link: bool,
    ) -> impl Future<Output = Result<i32, PasError>> + 'static {
        let call = ctx.host().fs().map(|fs| fs.metadata(path, follow_link));
        async move {
            let m = match call {
                Ok(f) => f.await,
                Err(e) => return Err(PasError::from(e)),
            };
            Ok(match m.map(|m| m.file_type) {
                Err(_) => 0,
                Ok(puy_ext::FileType::File) => 1,
                Ok(puy_ext::FileType::Dir) => 2,
                Ok(puy_ext::FileType::Symlink) => 3,
                Ok(puy_ext::FileType::Other) => 4,
            })
        }
    }

    /// Removes a file (`Fs.remove_file`).
    #[pascal_function(cancel = "complete")]
    pub fn remove_file(
        ctx: &mut CallCtx<'_>,
        path: &str,
    ) -> impl Future<Output = Result<bool, PasError>> + 'static {
        succeeds(ctx.host().fs().map(|fs| fs.remove_file(path)))
    }

    /// Renames a file or a directory (`Fs.rename`).
    #[pascal_function(cancel = "complete")]
    pub fn rename(
        ctx: &mut CallCtx<'_>,
        old_name: &str,
        new_name: &str,
    ) -> impl Future<Output = Result<bool, PasError>> + 'static {
        succeeds(ctx.host().fs().map(|fs| fs.rename(old_name, new_name)))
    }

    /// Creates a directory, with `Recursive` its missing parents too (`Fs.create_dir`).
    #[pascal_function(cancel = "complete")]
    pub fn create_dir(
        ctx: &mut CallCtx<'_>,
        path: &str,
        recursive: bool,
    ) -> impl Future<Output = Result<bool, PasError>> + 'static {
        succeeds(ctx.host().fs().map(|fs| fs.create_dir(path, recursive)))
    }

    /// Removes an empty directory (`Fs.remove_dir`).
    #[pascal_function(cancel = "complete")]
    pub fn remove_dir(
        ctx: &mut CallCtx<'_>,
        path: &str,
    ) -> impl Future<Output = Result<bool, PasError>> + 'static {
        succeeds(ctx.host().fs().map(|fs| fs.remove_dir(path)))
    }

    /// The working directory (`Os.current_dir`); `/` without the OS information (requirements
    /// §5.8). A failure of the host is an `EInOutError` with its kind.
    #[pascal_function]
    pub fn current_dir(ctx: &mut CallCtx<'_>) -> Result<String, PasError> {
        let Some(os) = ctx.host().os.as_deref_mut() else {
            return Ok("/".into());
        };
        os.current_dir().map_err(|e| {
            PasError::host(
                &e,
                format!("cannot get the working directory: {}", e.fixed_text()),
            )
        })
    }

    /// Changes the working directory (`Os.set_current_dir`).
    #[pascal_function]
    pub fn set_current_dir(ctx: &mut CallCtx<'_>, path: &str) -> Result<bool, PasError> {
        let os = ctx.host().os()?;
        Ok(os.set_current_dir(path).is_ok())
    }

    /// The OS as the host reports it (`Os.os_version`); empty names and version 0 without the
    /// OS information or when the host cannot tell (requirements §5.8).
    #[pascal_record(name = "TNativeOSVersion")]
    pub struct OsVersion {
        pub platform: String,
        pub arch: String,
        pub name: String,
        pub major: i64,
        pub minor: i64,
        pub build: i64,
    }

    #[pascal_function]
    pub fn os_version(ctx: &mut CallCtx<'_>) -> OsVersion {
        let v = ctx.host().os.as_deref_mut().map(|os| os.os_version());
        match v {
            Some(Ok(v)) => OsVersion {
                platform: v.platform,
                arch: v.arch,
                name: v.name,
                major: i64::from(v.major),
                minor: i64::from(v.minor),
                build: i64::from(v.build),
            },
            _ => OsVersion {
                platform: String::new(),
                arch: String::new(),
                name: String::new(),
                major: 0,
                minor: 0,
                build: 0,
            },
        }
    }

    /// The bytes `index..index + count` of `bytes`, or the `EEncodingError` of a range out of
    /// them (`docs/spec/stdlib/System.SysUtils/TEncoding.md` 3). The only check of the range:
    /// `TEncoding.GetString` passes its arguments through.
    fn range(bytes: &[u8], index: i32, count: i32) -> Result<&[u8], PasError> {
        usize::try_from(index)
            .ok()
            .zip(usize::try_from(count).ok())
            .and_then(|(i, c)| bytes.get(i..i.checked_add(c)?))
            .ok_or_else(|| {
                PasError::new(
                    "EEncodingError",
                    format!(
                        "byte index {index} and count {count} are out of the bounds of {} bytes",
                        bytes.len()
                    ),
                )
            })
    }

    /// `S` as UTF-8; a lone surrogate becomes U+FFFD (requirements §5.5).
    #[pascal_function]
    pub fn encode_utf8(s: PasStr<'_>) -> Vec<u8> {
        match s {
            PasStr::Ascii(a) => a.to_vec(),
            PasStr::Utf16(_) => s.to_string().into_bytes(),
        }
    }

    /// `S` as UTF-8; a lone surrogate is an `EEncodingError` (`TEncoding.UTF8Strict`).
    #[pascal_function]
    pub fn encode_utf8_strict(s: PasStr<'_>) -> Result<Vec<u8>, PasError> {
        let units = match s {
            PasStr::Ascii(a) => return Ok(a.to_vec()),
            PasStr::Utf16(u) => u,
        };
        let mut out = String::with_capacity(units.len());
        // The 1-based position of the next code unit, as Pascal counts a string's characters
        let mut pos = 1;
        for c in char::decode_utf16(units.iter().copied()) {
            match c {
                Ok(c) => {
                    out.push(c);
                    pos += c.len_utf16();
                }
                Err(e) => {
                    return Err(PasError::new(
                        "EEncodingError",
                        format!(
                            "the unpaired surrogate ${:04X} at position {pos} cannot be encoded \
                             as UTF-8",
                            e.unpaired_surrogate()
                        ),
                    ));
                }
            }
        }
        Ok(out.into_bytes())
    }

    /// The bytes `Index..Index + Count` of `B` read as UTF-8; an invalid sequence becomes U+FFFD
    /// (each maximal part of one, as the Unicode standard recommends).
    #[pascal_function]
    pub fn decode_utf8(b: &[u8], index: i32, count: i32) -> Result<PasString, PasError> {
        let bytes = range(b, index, count)?;
        Ok(PasString::from(String::from_utf8_lossy(bytes).into_owned()))
    }

    /// The bytes `Index..Index + Count` of `B` read as UTF-8; an invalid sequence is an
    /// `EEncodingError` (`TEncoding.UTF8Strict`).
    #[pascal_function]
    pub fn decode_utf8_strict(b: &[u8], index: i32, count: i32) -> Result<PasString, PasError> {
        let bytes = range(b, index, count)?;
        match std::str::from_utf8(bytes) {
            Ok(s) => Ok(PasString::from(s)),
            Err(e) => Err(PasError::new(
                "EEncodingError",
                format!(
                    "invalid UTF-8 at byte {}",
                    i64::from(index) + e.valid_up_to() as i64
                ),
            )),
        }
    }

    /// `S` as UTF-16, little-endian or big-endian; a lone surrogate is written as it is.
    #[pascal_function]
    pub fn encode_utf16(s: PasStr<'_>, big_endian: bool) -> Vec<u8> {
        let mut out = Vec::with_capacity(s.len() * 2);
        for u in s.units() {
            let pair = if big_endian {
                u.to_be_bytes()
            } else {
                u.to_le_bytes()
            };
            out.extend_from_slice(&pair);
        }
        out
    }

    /// The bytes `Index..Index + Count` of `B` read as UTF-16; lone surrogates are kept, and an
    /// odd last byte becomes U+FFFD.
    #[pascal_function]
    pub fn decode_utf16(
        b: &[u8],
        index: i32,
        count: i32,
        big_endian: bool,
    ) -> Result<PasString, PasError> {
        let bytes = range(b, index, count)?;
        let (pairs, rest) = bytes.as_chunks::<2>();
        let mut units: Vec<u16> = pairs
            .iter()
            .map(|&p| {
                if big_endian {
                    u16::from_be_bytes(p)
                } else {
                    u16::from_le_bytes(p)
                }
            })
            .collect();
        if !rest.is_empty() {
            units.push(0xFFFD);
        }
        Ok(PasString::from_utf16(units))
    }

    /// `S` as ASCII: each character past U+007F (a surrogate pair is one character, a lone
    /// surrogate too) becomes `?`.
    #[pascal_function]
    pub fn encode_ascii(s: PasStr<'_>) -> Vec<u8> {
        match s {
            PasStr::Ascii(a) => a.to_vec(),
            PasStr::Utf16(_) => s
                .chars()
                .map(|c| if c.is_ascii() { c as u8 } else { b'?' })
                .collect(),
        }
    }

    /// The bytes `Index..Index + Count` of `B` read as ASCII: a byte past $7F becomes `?`.
    #[pascal_function]
    pub fn decode_ascii(b: &[u8], index: i32, count: i32) -> Result<PasString, PasError> {
        let bytes = range(b, index, count)?;
        let s: String = bytes
            .iter()
            .map(|&b| if b.is_ascii() { b as char } else { '?' })
            .collect();
        Ok(PasString::from(s))
    }

    /// Encode one byte per character, replacing unrepresentable characters and lone surrogates.
    #[pascal_function]
    pub fn encode_latin1(s: PasStr<'_>) -> Vec<u8> {
        match s {
            PasStr::Ascii(a) => a.to_vec(),
            PasStr::Utf16(_) => s.chars().map(|c| u8::try_from(c).unwrap_or(b'?')).collect(),
        }
    }

    /// ISO-8859-1 maps every byte directly to its code unit, including $80..$9F.
    #[pascal_function]
    pub fn decode_latin1(b: &[u8], index: i32, count: i32) -> Result<PasString, PasError> {
        let bytes = range(b, index, count)?;
        Ok(PasString::from_utf16(bytes.iter().copied().map(u16::from).collect()))
    }

    /// The milliseconds of a day.
    const MS_PER_DAY: i64 = 86_400_000;
    /// The days from 1899-12-30 to 1970-01-01 (`UnixDateDelta`).
    const UNIX_DATE_DELTA: i64 = 25_569;
    /// The days from 0000-03-01 to 1970-01-01 in the proleptic Gregorian calendar.
    const MARCH_0_TO_UNIX: i64 = 719_468;
    /// The days of 400 years.
    const DAYS_PER_ERA: i64 = 146_097;

    /// The parts of the milliseconds from 1899-12-30; the day of the week is 1 (Sunday) to 7.
    struct MillisParts {
        year: u16,
        month: u16,
        day: u16,
        hour: u16,
        minute: u16,
        second: u16,
        millisecond: u16,
        day_of_week: u16,
    }

    /// The `TDateTime` of 0001-01-01 is above this (a value whose `Trunc` is -693594 is in the
    /// year 0).
    const BEFORE_FIRST_DAY: f64 = -693_594.0;
    /// The `TDateTime` of 10000-01-01.
    const END_DAY: f64 = 2_958_466.0;
    /// What `millis_of_date_time` gives for a value outside the years 1 to 9999 and for NaN
    /// (`Low(Int64)`); the Pascal side raises its exception then.
    const OUT_OF_RANGE: i64 = i64::MIN;

    /// The milliseconds from 1899-12-30 of a `TDateTime` (before that day the fraction counts
    /// away from zero: -1.25 is 1899-12-29 06:00), rounded to the millisecond, half to even as
    /// `Round`; `Low(Int64)` outside the years 1 to 9999 and for NaN. The only check of the
    /// range: the Pascal units raise their exception on `Low(Int64)`.
    #[pascal_function]
    pub fn millis_of_date_time(value: f64) -> i64 {
        // NaN fails both comparisons
        if !(value > BEFORE_FIRST_DAY && value < END_DAY) {
            return OUT_OF_RANGE;
        }
        let days = value.trunc();
        let in_day = ((value - days).abs() * MS_PER_DAY as f64).round_ties_even();
        days as i64 * MS_PER_DAY + in_day as i64
    }

    /// The milliseconds from 1899-12-30 of 0001-01-01 and of 10000-01-01: the range of the years 1
    /// to 9999 is `MIN_MILLIS..END_MILLIS`.
    const MIN_MILLIS: i64 = (BEFORE_FIRST_DAY as i64 + 1) * MS_PER_DAY;
    const END_MILLIS: i64 = END_DAY as i64 * MS_PER_DAY;
    /// The ticks (100 nanoseconds, `TTimeSpan`'s) of a millisecond.
    const TICKS_PER_MILLI: i64 = 10_000;

    /// `millis` (from 1899-12-30, in the range) moved by `ticks` of `TTimeSpan`, forward or
    /// `back`: the ticks rounded to the nearest millisecond (ties to even, as `Round`) and added
    /// as `AddMilliseconds` adds them. `None` when the result is outside the years 1 to 9999
    /// (`TDateTime + TTimeSpan` and `TDateTime - TTimeSpan`, through `System.Native`).
    pub fn shifted_millis(millis: i64, ticks: i64, back: bool) -> Option<i64> {
        let mut step = ticks.div_euclid(TICKS_PER_MILLI);
        let rest = ticks.rem_euclid(TICKS_PER_MILLI);
        if rest > TICKS_PER_MILLI / 2 || (rest == TICKS_PER_MILLI / 2 && step % 2 != 0) {
            step += 1;
        }
        // |step| is below 2^50 and |millis| below 2^49: neither the negation nor the sum
        // overflows
        let result = if back { millis - step } else { millis + step };
        (MIN_MILLIS..END_MILLIS).contains(&result).then_some(result)
    }

    /// The `TDateTime` of milliseconds from 1899-12-30.
    #[pascal_function]
    pub fn date_time_of_millis(millis: i64) -> f64 {
        let days = millis.div_euclid(MS_PER_DAY);
        let fraction = millis.rem_euclid(MS_PER_DAY) as f64 / MS_PER_DAY as f64;
        if days >= 0 {
            days as f64 + fraction
        } else {
            days as f64 - fraction
        }
    }

    /// The year, the month, the day, the hour, the minute, the second, the millisecond and the
    /// day of the week (1, Sunday, to 7) of milliseconds from 1899-12-30, as one number whose
    /// decimal digits are `yyyymmddhhnnsszzzw` (`DecodeDate`, `DecodeTime`, `DayOfWeek`). A
    /// record would cross field by field, which costs more than the whole calculation; the
    /// Pascal side takes the digits apart.
    #[pascal_function]
    pub fn packed_parts_of_millis(millis: i64) -> i64 {
        let p = parts(millis);
        let date = (i64::from(p.year) * 100 + i64::from(p.month)) * 100 + i64::from(p.day);
        let time = (i64::from(p.hour) * 100 + i64::from(p.minute)) * 100 + i64::from(p.second);
        ((date * 1_000_000 + time) * 1000 + i64::from(p.millisecond)) * 10
            + i64::from(p.day_of_week)
    }

    /// The days from 1899-12-30 of the date `year-month-day` (a valid one: the Pascal side
    /// checks it).
    #[pascal_function]
    pub fn days_of_date(year: u16, month: u16, day: u16) -> i64 {
        let (month, day) = (i64::from(month), i64::from(day));
        // The year counted from March, so that the leap day is the last day of a year
        let year = i64::from(year) - i64::from(month <= 2);
        let era = year.div_euclid(400);
        let year_of_era = year - era * 400;
        let month_from_march = if month > 2 { month - 3 } else { month + 9 };
        let day_of_year = (153 * month_from_march + 2) / 5 + day - 1;
        let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
        era * DAYS_PER_ERA + day_of_era - MARCH_0_TO_UNIX + UNIX_DATE_DELTA
    }

    /// The text of `Format` with the parts of milliseconds from 1899-12-30 in place of its
    /// specifiers (`FormatDateTime`).
    #[pascal_function]
    pub fn format_millis(format: PasStr<'_>, millis: i64) -> PasString {
        let units: Vec<u16> = match format {
            PasStr::Ascii(a) => a.iter().map(|&b| u16::from(b)).collect(),
            PasStr::Utf16(u) => u.to_vec(),
        };
        let mut out = Vec::with_capacity(units.len() + 16);
        format_into(&mut out, &units, &parts(millis));
        PasString::from_utf16(out)
    }

    /// The ISO 8601 text of milliseconds from 1899-12-30: `yyyy-mm-ddThh:nn:ss`, with `.zzz`
    /// when the milliseconds are not 0 (`DateTimeToStr`, the format `c`, `TDateTime.ToString`).
    #[pascal_function]
    pub fn iso_text_of_millis(millis: i64) -> PasString {
        let mut out = Vec::with_capacity(23);
        push_iso_text(&mut out, &parts(millis));
        PasString::from_utf16(out)
    }

    fn push_iso_text(out: &mut Vec<u16>, p: &MillisParts) {
        push_num(out, p.year, 4);
        out.push(DATE_SEPARATOR);
        push_num(out, p.month, 2);
        out.push(DATE_SEPARATOR);
        push_num(out, p.day, 2);
        out.push(u16::from(b'T'));
        push_num(out, p.hour, 2);
        out.push(TIME_SEPARATOR);
        push_num(out, p.minute, 2);
        out.push(TIME_SEPARATOR);
        push_num(out, p.second, 2);
        if p.millisecond != 0 {
            out.push(u16::from(b'.'));
            push_num(out, p.millisecond, 3);
        }
    }

    fn parts(millis: i64) -> MillisParts {
        let days = millis.div_euclid(MS_PER_DAY);
        let in_day = millis.rem_euclid(MS_PER_DAY);
        let z = days - UNIX_DATE_DELTA + MARCH_0_TO_UNIX;
        let era = z.div_euclid(DAYS_PER_ERA);
        let day_of_era = z - era * DAYS_PER_ERA;
        let year_of_era = (day_of_era - day_of_era / 1460 + day_of_era / 36524
            - day_of_era / (DAYS_PER_ERA - 1))
            / 365;
        let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
        let month_from_march = (5 * day_of_year + 2) / 153;
        let day = day_of_year - (153 * month_from_march + 2) / 5 + 1;
        let month = if month_from_march < 10 {
            month_from_march + 3
        } else {
            month_from_march - 9
        };
        let year = year_of_era + era * 400 + i64::from(month <= 2);
        // The parts of a value in the years 1 to 9999 fit a Word; `as` keeps others from
        // panicking
        MillisParts {
            year: year as u16,
            month: month as u16,
            day: day as u16,
            hour: (in_day / 3_600_000) as u16,
            minute: (in_day / 60_000 % 60) as u16,
            second: (in_day / 1000 % 60) as u16,
            millisecond: (in_day % 1000) as u16,
            // 1899-12-30 was a Saturday (7)
            day_of_week: ((days % 7 + 13) % 7 + 1) as u16,
        }
    }

    // The fixed formats (requirements §5.11)
    const SHORT_DATE_FORMAT: &str = "yyyy-mm-dd";
    const LONG_DATE_FORMAT: &str = "dddd, mmmm d, yyyy";
    const SHORT_TIME_FORMAT: &str = "hh:nn";
    const LONG_TIME_FORMAT: &str = "hh:nn:ss";
    const DATE_SEPARATOR: u16 = b'-' as u16;
    const TIME_SEPARATOR: u16 = b':' as u16;
    const MONTH_NAMES: [&str; 12] = [
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ];
    const DAY_NAMES: [&str; 7] = [
        "Sunday",
        "Monday",
        "Tuesday",
        "Wednesday",
        "Thursday",
        "Friday",
        "Saturday",
    ];

    /// The code unit with an ASCII letter in upper case (`UpCase`).
    fn up(c: u16) -> u16 {
        if (u16::from(b'a')..=u16::from(b'z')).contains(&c) {
            c - 32
        } else {
            c
        }
    }

    /// Whether `f` has `word` (upper case ASCII) at `i`, in any case.
    fn has_at(f: &[u16], i: usize, word: &str) -> bool {
        f.get(i..i + word.len())
            .is_some_and(|s| s.iter().zip(word.bytes()).all(|(&c, b)| up(c) == u16::from(b)))
    }

    fn push_str(out: &mut Vec<u16>, s: &str) {
        out.extend(s.bytes().map(u16::from));
    }

    /// `n` in decimal, with zeros before it up to `width` digits.
    fn push_num(out: &mut Vec<u16>, n: u16, width: usize) {
        // The digits from the last one (a u16 has at most 5)
        let mut digits = [0u16; 5];
        let mut len = 0;
        let mut rest = n;
        loop {
            digits[len] = u16::from(b'0') + rest % 10;
            len += 1;
            rest /= 10;
            if rest == 0 {
                break;
            }
        }
        out.extend(std::iter::repeat_n(u16::from(b'0'), width.saturating_sub(len)));
        out.extend(digits[..len].iter().rev());
    }

    /// The English name: its first three letters when not `long`.
    fn push_name(out: &mut Vec<u16>, name: &str, long: bool) {
        push_str(out, if long { name } else { &name[..3] });
    }

    /// Whether the format, outside its quoted text, has an AM/PM specifier (the hours are then
    /// 1 to 12).
    fn has_am_pm(f: &[u16]) -> bool {
        let mut i = 0;
        while i < f.len() {
            let c = f[i];
            if c == u16::from(b'\'') || c == u16::from(b'"') {
                i += 1;
                while i < f.len() && f[i] != c {
                    i += 1;
                }
            } else if up(c) == u16::from(b'A')
                && (has_at(f, i, "AM/PM") || has_at(f, i, "A/P") || has_at(f, i, "AMPM"))
            {
                return true;
            }
            i += 1;
        }
        false
    }

    fn format_str(out: &mut Vec<u16>, format: &str, p: &MillisParts) {
        let units: Vec<u16> = format.bytes().map(u16::from).collect();
        format_into(out, &units, p);
    }

    /// The text of the format `f` (`docs/spec/stdlib/System.SysUtils/DateTime.md` 4) for the
    /// parts `p`.
    fn format_into(out: &mut Vec<u16>, f: &[u16], p: &MillisParts) {
        let clock12 = has_am_pm(f);
        let mut after_hour = false;
        let mut i = 0;
        while i < f.len() {
            let c = up(f[i]);
            // The length of the run of the same letter
            let mut n = 1;
            while i + n < f.len() && up(f[i + n]) == c {
                n += 1;
            }
            match u8::try_from(c).unwrap_or(0) {
                q @ (b'\'' | b'"') => {
                    let close = f[i + 1..]
                        .iter()
                        .position(|&u| u == u16::from(q))
                        .map_or(f.len(), |k| i + 1 + k);
                    out.extend_from_slice(&f[i + 1..close]);
                    i = close + 1;
                    continue;
                }
                b'C' => {
                    push_iso_text(out, p);
                    n = 1;
                }
                b'D' => match n {
                    1 => push_num(out, p.day, 1),
                    2 => push_num(out, p.day, 2),
                    3 | 4 => push_name(out, DAY_NAMES[usize::from(p.day_of_week - 1)], n == 4),
                    5 => format_str(out, SHORT_DATE_FORMAT, p),
                    _ => {
                        n = 6;
                        format_str(out, LONG_DATE_FORMAT, p);
                    }
                },
                // `m` right after the hours is the minutes
                b'M' if after_hour => {
                    n = n.min(2);
                    push_num(out, p.minute, n);
                }
                b'M' => match n {
                    1 | 2 => push_num(out, p.month, n),
                    _ => {
                        n = n.min(4);
                        push_name(out, MONTH_NAMES[usize::from(p.month - 1)], n == 4);
                    }
                },
                // Two digits up to `yy`; three or more letters, the whole run, four digits
                b'Y' if n <= 2 => push_num(out, p.year % 100, 2),
                b'Y' => push_num(out, p.year, 4),
                b'H' => {
                    let hour = match p.hour % 12 {
                        0 if clock12 => 12,
                        h if clock12 => h,
                        _ => p.hour,
                    };
                    n = n.min(2);
                    push_num(out, hour, n);
                }
                b'N' => {
                    n = n.min(2);
                    push_num(out, p.minute, n);
                }
                b'S' => {
                    n = n.min(2);
                    push_num(out, p.second, n);
                }
                // `z` and `zz`: one specifier, without padding
                b'Z' if n < 3 => push_num(out, p.millisecond, 1),
                b'Z' => {
                    n = 3;
                    push_num(out, p.millisecond, 3);
                }
                b'T' if n == 1 => format_str(out, SHORT_TIME_FORMAT, p),
                b'T' => {
                    n = 2;
                    format_str(out, LONG_TIME_FORMAT, p);
                }
                b'A' => {
                    let pm = p.hour >= 12;
                    if has_at(f, i, "AM/PM") {
                        n = 5;
                        let at = if pm { i + 3 } else { i };
                        out.extend_from_slice(&f[at..at + 2]);
                    } else if has_at(f, i, "A/P") {
                        n = 3;
                        out.push(f[if pm { i + 2 } else { i }]);
                    } else if has_at(f, i, "AMPM") {
                        n = 4;
                        push_str(out, if pm { "PM" } else { "AM" });
                    } else {
                        n = 1;
                        out.push(f[i]);
                    }
                }
                b'/' => {
                    n = 1;
                    out.push(DATE_SEPARATOR);
                }
                b':' => {
                    n = 1;
                    out.push(TIME_SEPARATOR);
                }
                _ => {
                    n = 1;
                    out.push(f[i]);
                }
            }
            match u8::try_from(c).unwrap_or(0) {
                b'H' => after_hour = true,
                b'D' | b'M' | b'Y' | b'N' | b'S' | b'Z' | b'T' | b'C' => after_hour = false,
                _ => {}
            }
            i += n;
        }
    }
}
