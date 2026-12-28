// Dates and times as TDateTime (docs/spec/stdlib/System.SysUtils/DateTime.md): the days from
// 1899-12-30 with the time of day as the fraction. The formats are fixed whatever the OS's
// locale (requirements §5.11): dates yyyy-mm-dd, times hh:nn:ss, English names.

const
  HoursPerDay = 24;
  MinsPerHour = 60;
  SecsPerMin = 60;
  MSecsPerSec = 1000;
  MinsPerDay = 1440;
  SecsPerDay = 86400;
  MSecsPerDay = 86400000;
  /// The days from 0000-12-31 to 1899-12-30, the day 0 of `TDateTime`: 0001-01-01 is day 1.
  DateDelta = 693594;
  /// The days from 1899-12-30, the day 0 of `TDateTime`, to 1970-01-01.
  UnixDateDelta = 25569;

/// The local date and time, to the millisecond. The time zone is that of the environment variable
/// `TZ`, else the OS's; UTC on a target that cannot tell. Raises `ENotSupportedException` when the
/// host has no clock. For a point in time that does not depend on the time zone, use
/// `TInstant.Now`.
function Now: TDateTime;
/// The local date: `Now` with the time 0:00.
function Date: TDateTime;
/// The local time of day: `Now` without the date.
function Time: TDateTime;

function IsLeapYear(Year: Word): Boolean;
/// The day of the week, 1 (Sunday) to 7 (Saturday). `DayOfTheWeek` of `System.DateUtils` counts
/// from Monday.
function DayOfWeek(const DateTime: TDateTime): Word;

/// The date at 0:00. The years are 1 to 9999; raises `EConvertError` for a date that does not
/// exist.
function EncodeDate(Year, Month, Day: Word): TDateTime;
/// The time of day, as the fraction of a day. Raises `EConvertError` outside 0:00:00.000 to
/// 23:59:59.999.
function EncodeTime(Hour, Min, Sec, MSec: Word): TDateTime;
/// `EncodeDate` that returns `False`, with `Date` 0, for a date that does not exist.
function TryEncodeDate(Year, Month, Day: Word; out Date: TDateTime): Boolean;
/// `EncodeTime` that returns `False`, with `Time` 0, for a time that does not exist.
function TryEncodeTime(Hour, Min, Sec, MSec: Word; out Time: TDateTime): Boolean;
/// The parts of the date. The value is first rounded to the millisecond, so a time within half a
/// millisecond of midnight gives the next day. Raises `ERangeError` outside the years 1 to 9999.
procedure DecodeDate(const DateTime: TDateTime; out Year, Month, Day: Word);
/// The parts of the time of day, rounded to the millisecond. Raises `ERangeError` outside the
/// years 1 to 9999.
procedure DecodeTime(const DateTime: TDateTime; out Hour, Min, Sec, MSec: Word);
/// `DecodeDate` with the day of the week in `DOW`, 1 (Sunday) to 7 (Saturday). Returns whether the
/// year is a leap year.
function DecodeDateFully(const DateTime: TDateTime; out Year, Month, Day, DOW: Word): Boolean;
/// Puts the date of `NewDate` in `DateTime` and keeps the time of day.
procedure ReplaceDate(var DateTime: TDateTime; const NewDate: TDateTime);
/// Puts the time of day of `NewTime` in `DateTime` and keeps the date.
procedure ReplaceTime(var DateTime: TDateTime; const NewTime: TDateTime);
/// The same day and time `NumberOfMonths` months later, or earlier when it is negative. A day the
/// month does not have becomes its last day: a month after 2024-01-31 is 2024-02-29. Raises
/// `ERangeError` outside the years 1 to 9999.
function IncMonth(const DateTime: TDateTime; NumberOfMonths: Integer = 1): TDateTime;

/// `yyyy-mm-dd`, whatever the locale of the OS.
function DateToStr(const DateTime: TDateTime): string;
/// `hh:nn:ss` with 24 hours, whatever the locale of the OS.
function TimeToStr(const DateTime: TDateTime): string;
/// ISO 8601: `yyyy-mm-ddThh:nn:ss`, with `.zzz` when the milliseconds are not 0. The time is
/// written at midnight too. `StrToDateTime` reads it back.
function DateTimeToStr(const DateTime: TDateTime): string;
/// The date and time in a format of these specifiers, in either case. The names are English and
/// the separators fixed, whatever the locale of the OS.
///
/// - `yy`, `yyyy`: the year. `m`, `mm`, `mmm`, `mmmm`: the month, as a number, `Mar` or `March`.
///   Right after an hour, `m` and `mm` are the minutes.
/// - `d`, `dd`: the day. `ddd`, `dddd`: `Sat`, `Saturday`.
/// - `h`, `hh`, `n`, `nn`, `s`, `ss`, `z`, `zzz`: the hours, minutes, seconds and milliseconds.
///   With `am/pm`, `a/p` or `ampm`, 12 hours.
/// - `c`: as `DateTimeToStr`. `ddddd`, `dddddd`: the short and the long date. `t`, `tt`: the time
///   without and with the seconds.
/// - `/` writes `-`, and `:` writes `:`. Text in quotes, and any other character, is written as it
///   is: `yyyy'/'mm'/'dd` for slashes.
///
/// ```pascal
/// uses System.SysUtils;
///
/// var D := EncodeDate(2026, 3, 7) + EncodeTime(14, 5, 9, 0);
/// WriteLn(FormatDateTime('dddd, d mmmm yyyy', D)); // => Saturday, 7 March 2026
/// WriteLn(FormatDateTime('h:nn am/pm', D));        // => 2:05 pm
/// ```
function FormatDateTime(const Format: string; const DateTime: TDateTime): string;

/// Reads `yyyy-mm-dd`, with spaces around it. Leading zeros can be left out (`2026-3-7`). The year
/// is taken as written: `26` is the year 26. Raises `EConvertError` for any other text.
function StrToDate(const S: string): TDateTime;
/// Reads `hh:nn`, `hh:nn:ss` or `hh:nn:ss.zzz`, with 24 hours and spaces around it. Leading zeros
/// can be left out (`9:05`), and `.5` is 500 milliseconds. Raises `EConvertError` for any other
/// text.
function StrToTime(const S: string): TDateTime;
/// Reads a date as `StrToDate`, alone or followed by a `T` or spaces and a time as `StrToTime`:
/// what `DateTimeToStr` writes. Raises `EConvertError` for any other text, and for a time zone
/// (`Z`, `+09:00`): `TInstant.Parse` reads those.
function StrToDateTime(const S: string): TDateTime;
/// `StrToDate` that returns `False`, with `Value` 0, instead of raising.
function TryStrToDate(const S: string; out Value: TDateTime): Boolean;
/// `StrToTime` that returns `False`, with `Value` 0, instead of raising.
function TryStrToTime(const S: string; out Value: TDateTime): Boolean;
/// `StrToDateTime` that returns `False`, with `Value` 0, instead of raising.
function TryStrToDateTime(const S: string; out Value: TDateTime): Boolean;

/// Waits. The other tasks of the isolate run meanwhile; `Sleep(0)` lets those that are ready run
/// first. Changes of the OS's clock do not matter. What was written to the standard output is
/// flushed before the wait. In a test with the virtual clock of `Puy.Testing`, the clock moves on
/// at once instead. Raises `ENotSupportedException` when the host has no clock.
procedure Sleep(Milliseconds: Cardinal);
