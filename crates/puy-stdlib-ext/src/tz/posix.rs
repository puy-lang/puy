//! POSIX TZ strings (`EST5EDT,M3.2.0,M11.1.0`): the rule after the last transition of a zone
//! (the footer of TZif, RFC 8536 3.3) and the `TZ` environment variable.
//!
//! The grammar is POSIX's with the extensions of RFC 8536 3.3.1: the hours of a rule's time
//! range over -167..=167. A daylight saving name with no rule takes the rule of the United
//! States (`M3.2.0,M11.1.0`), as C libraries that read `posixrules` do.

use std::fmt;

use super::LocalType;

/// A malformed POSIX TZ string: the byte offset where reading stopped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PosixTzError {
    pub position: usize,
}

impl fmt::Display for PosixTzError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "invalid POSIX TZ string at byte {}", self.position)
    }
}

impl std::error::Error for PosixTzError {}

/// The day of the year a rule changes on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RuleDate {
    /// `Jn`: day 1..=365, February 29 never counted.
    Julian(u16),
    /// `n`: day 0..=365, February 29 counted in leap years.
    Zero(u16),
    /// `Mm.w.d`: weekday `d` (0 = Sunday) of week `w` (5 = the last) of month `m`.
    Month { month: u8, week: u8, weekday: u8 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct RuleTime {
    date: RuleDate,
    /// Seconds after the local midnight, in the local time in effect before the change.
    seconds: i32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Daylight {
    local_type: LocalType,
    start: RuleTime,
    end: RuleTime,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct PosixTz {
    standard: LocalType,
    daylight: Option<Daylight>,
}

const DEFAULT_TIME: i32 = 2 * 3600;

struct Reader<'a> {
    text: &'a [u8],
    pos: usize,
}

impl Reader<'_> {
    fn error(&self) -> PosixTzError {
        PosixTzError { position: self.pos }
    }

    fn peek(&self) -> Option<u8> {
        self.text.get(self.pos).copied()
    }

    fn eat(&mut self, byte: u8) -> bool {
        let found = self.peek() == Some(byte);
        if found {
            self.pos += 1;
        }
        found
    }

    fn name(&mut self) -> Result<String, PosixTzError> {
        let start = self.pos;
        let (from, to) = if self.eat(b'<') {
            let from = self.pos;
            while self
                .peek()
                .is_some_and(|b| b.is_ascii_alphanumeric() || b == b'+' || b == b'-')
            {
                self.pos += 1;
            }
            let to = self.pos;
            if !self.eat(b'>') {
                return Err(self.error());
            }
            (from, to)
        } else {
            while self.peek().is_some_and(|b| b.is_ascii_alphabetic()) {
                self.pos += 1;
            }
            (start, self.pos)
        };
        if to - from < 3 {
            return Err(PosixTzError { position: start });
        }
        Ok(String::from_utf8_lossy(&self.text[from..to]).into_owned())
    }

    fn number(&mut self, max: u32) -> Result<u32, PosixTzError> {
        let start = self.pos;
        let mut value: u32 = 0;
        while let Some(digit) = self.peek().filter(u8::is_ascii_digit) {
            value = value * 10 + u32::from(digit - b'0');
            if value > max {
                return Err(PosixTzError { position: start });
            }
            self.pos += 1;
        }
        if self.pos == start {
            return Err(self.error());
        }
        Ok(value)
    }

    /// `[+-]hh[:mm[:ss]]` in seconds, with the hours up to `max_hours`.
    fn hms(&mut self, max_hours: u32) -> Result<i32, PosixTzError> {
        let negative = if self.eat(b'-') {
            true
        } else {
            self.eat(b'+');
            false
        };
        let mut seconds = self.number(max_hours)? * 3600;
        if self.eat(b':') {
            seconds += self.number(59)? * 60;
            if self.eat(b':') {
                seconds += self.number(59)?;
            }
        }
        let seconds = i32::try_from(seconds).expect("at most 167 hours");
        Ok(if negative { -seconds } else { seconds })
    }

    fn rule_time(&mut self) -> Result<RuleTime, PosixTzError> {
        let date = if self.eat(b'J') {
            let start = self.pos;
            match self.number(365)? {
                0 => return Err(PosixTzError { position: start }),
                day => RuleDate::Julian(day as u16),
            }
        } else if self.eat(b'M') {
            let start = self.pos;
            let month = self.number(12)?;
            if month == 0 || !self.eat(b'.') {
                return Err(PosixTzError { position: start });
            }
            let start = self.pos;
            let week = self.number(5)?;
            if week == 0 || !self.eat(b'.') {
                return Err(PosixTzError { position: start });
            }
            let weekday = self.number(6)?;
            RuleDate::Month {
                month: month as u8,
                week: week as u8,
                weekday: weekday as u8,
            }
        } else {
            RuleDate::Zero(self.number(365)? as u16)
        };
        let seconds = if self.eat(b'/') {
            self.hms(167)?
        } else {
            DEFAULT_TIME
        };
        Ok(RuleTime { date, seconds })
    }
}

impl PosixTz {
    pub(super) fn parse(text: &str) -> Result<PosixTz, PosixTzError> {
        let mut reader = Reader {
            text: text.as_bytes(),
            pos: 0,
        };
        let name = reader.name()?;
        // POSIX offsets are hours west of UTC.
        let offset = -reader.hms(24)?;
        let standard = LocalType {
            utc_offset: offset,
            is_dst: false,
            abbreviation: name,
        };
        let daylight = if reader.peek().is_some() {
            let name = reader.name()?;
            let offset = match reader.peek() {
                Some(b',') | None => offset + 3600,
                Some(_) => -reader.hms(24)?,
            };
            let (start, end) = if reader.eat(b',') {
                let start = reader.rule_time()?;
                if !reader.eat(b',') {
                    return Err(reader.error());
                }
                (start, reader.rule_time()?)
            } else {
                let us = |month, week| RuleTime {
                    date: RuleDate::Month {
                        month,
                        week,
                        weekday: 0,
                    },
                    seconds: DEFAULT_TIME,
                };
                (us(3, 2), us(11, 1))
            };
            let local_type = LocalType {
                utc_offset: offset,
                is_dst: true,
                abbreviation: name,
            };
            Some(Daylight {
                local_type,
                start,
                end,
            })
        } else {
            None
        };
        if reader.peek().is_some() {
            return Err(reader.error());
        }
        Ok(PosixTz { standard, daylight })
    }

    pub(super) fn standard(&self) -> &LocalType {
        &self.standard
    }

    pub(super) fn local_type_at(&self, time: i64) -> &LocalType {
        let Some(daylight) = &self.daylight else {
            return &self.standard;
        };
        let year = year_of(time.saturating_add(i64::from(self.standard.utc_offset)));
        // The latest change at or before `time`, without allocating (this runs for every
        // instant after a zone's last transition). The year before decides the type at the
        // start of `year`; the year after counts too, as a rule's time can reach back 167 hours.
        // At the same instant the start wins, as in `changes`.
        let mut latest: Option<(i64, u8, &LocalType)> = None;
        for year in [year - 1, year, year + 1] {
            let start = daylight.start.instant(year, self.standard.utc_offset);
            let end = daylight.end.instant(year, daylight.local_type.utc_offset);
            for (at, order, local_type) in
                [(end, 0, &self.standard), (start, 1, &daylight.local_type)]
            {
                if at <= time && latest.is_none_or(|(a, o, _)| (at, order) > (a, o)) {
                    latest = Some((at, order, local_type));
                }
            }
        }
        latest.map_or(&self.standard, |(_, _, local_type)| local_type)
    }

    /// The changes in `(from, to]`, in order (a change may keep the type).
    pub(super) fn transitions_between(&self, from: i64, to: i64) -> Vec<(i64, &LocalType)> {
        let Some(daylight) = &self.daylight else {
            return Vec::new();
        };
        let offset = i64::from(self.standard.utc_offset);
        let first = year_of(from.saturating_add(offset)) - 1;
        let last = year_of(to.saturating_add(offset)) + 1;
        let mut changes = self.changes(daylight, first, last);
        changes.retain(|&(at, _)| from < at && at <= to);
        changes
    }

    /// The starts and ends of daylight saving time in the years `first..=last`, by instant;
    /// at the same instant the end comes first, so that a rule of daylight saving time all
    /// year (`EST5EDT,0/0,J365/25`) stays in daylight saving time.
    fn changes<'a>(
        &'a self,
        daylight: &'a Daylight,
        first: i64,
        last: i64,
    ) -> Vec<(i64, &'a LocalType)> {
        let mut changes = Vec::new();
        for year in first..=last {
            let start = daylight.start.instant(year, self.standard.utc_offset);
            let end = daylight.end.instant(year, daylight.local_type.utc_offset);
            changes.push((start, 1, &daylight.local_type));
            changes.push((end, 0, &self.standard));
        }
        changes.sort_by_key(|&(at, order, _)| (at, order));
        changes
            .into_iter()
            .map(|(at, _, local_type)| (at, local_type))
            .collect()
    }
}

impl RuleTime {
    /// The instant of the change in `year`, whose time is in the local time of `offset`.
    fn instant(&self, year: i64, offset: i32) -> i64 {
        let day = match self.date {
            RuleDate::Julian(day) => {
                let day = i64::from(day) - 1;
                let leap_day = is_leap(year) && day >= 59;
                days_from_civil(year, 1, 1) + day + i64::from(leap_day)
            }
            RuleDate::Zero(day) => days_from_civil(year, 1, 1) + i64::from(day),
            RuleDate::Month {
                month,
                week,
                weekday,
            } => {
                let first = days_from_civil(year, month, 1);
                // 1970-01-01 was a Thursday (weekday 4).
                let first_weekday = (first + 4).rem_euclid(7);
                let mut day =
                    (i64::from(weekday) - first_weekday).rem_euclid(7) + 7 * (i64::from(week) - 1);
                if day >= i64::from(days_in_month(year, month)) {
                    day -= 7;
                }
                first + day
            }
        };
        day.saturating_mul(86400)
            .saturating_add(i64::from(self.seconds))
            .saturating_sub(i64::from(offset))
    }
}

fn is_leap(year: i64) -> bool {
    year % 4 == 0 && (year % 100 != 0 || year % 400 == 0)
}

fn days_in_month(year: i64, month: u8) -> u8 {
    match month {
        2 if is_leap(year) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// Days from 1970-01-01 to the date of the proleptic Gregorian calendar.
pub(super) fn days_from_civil(year: i64, month: u8, day: u8) -> i64 {
    // Count from March, so that the leap day ends a year of 400-year eras.
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let year_of_era = year.rem_euclid(400);
    let month_from_march = (i64::from(month) + 9) % 12;
    let day_of_year = (153 * month_from_march + 2) / 5 + i64::from(day) - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

/// The year of the proleptic Gregorian calendar that holds `seconds` after 1970-01-01T00:00.
fn year_of(seconds: i64) -> i64 {
    let days = seconds.div_euclid(86400) + 719_468;
    let era = days.div_euclid(146_097);
    let day_of_era = days.rem_euclid(146_097);
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_from_march = (5 * day_of_year + 2) / 153;
    year_of_era + era * 400 + i64::from(month_from_march >= 10)
}
