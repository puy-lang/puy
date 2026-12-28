// The helper of TDateTime (docs/spec/stdlib/System.SysUtils/DateTime.md chapter 7), a part of its
// own: a file that writes TDateTime reads it, and it reads TTimeSpan of System (Subtract); a file
// that only calls Now, Sleep or the other routines of DateTime reads neither.
// The other parts of System.SysUtils write TDateTime without reading this part (the build leaves
// the type of a helper out of the refs of the other parts of its unit; docs/spec/collections.md
// 1.2), so they must not use the members of TDateTimeHelper (D.Year): call DecodeDate and the
// other routines instead, or the part fails to compile in a program that does not write
// TDateTime.

type
  /// The members of `TDateTime`, `TDate` and `TTime`: the routines of this unit as methods of the
  /// value. The value holds no time zone; `Puy.Time` has date-times that do.
  ///
  /// ```pascal
  /// uses System.SysUtils;
  ///
  /// var D := TDateTime.Create(2026, 1, 31, 9, 30);
  /// WriteLn(D.AddMonths(1).ToString);                 // => 2026-02-28T09:30:00
  /// WriteLn(D.AddDays(1).Subtract(D).TotalHours:0:0); // => 24
  /// ```
  TDateTimeHelper = record helper for TDateTime
    /// Raises `EConvertError` for a date or a time that does not exist.
    class function Create(
      Year, Month, Day: Word;
      Hour: Word = 0;
      Minute: Word = 0;
      Second: Word = 0;
      Millisecond: Word = 0
    ): TDateTime; static;
    /// The local date and time, as the function `Now`.
    class function Now: TDateTime; static;
    /// The local date with the time 0:00.
    class function Today: TDateTime; static;
    /// Reads `yyyy-mm-dd`, alone or with a time, as `StrToDateTime`: what `ToString` writes. Raises
    /// `EConvertError` for any other text.
    class function Parse(const S: string): TDateTime; static;
    /// `Parse` that returns `False`, with `Value` 0, instead of raising.
    class function TryParse(const S: string; out Value: TDateTime): Boolean; static;
    // The parts of DecodeDate and DecodeTime (ERangeError outside the years 1 to 9999)
    function Year: Word;
    function Month: Word;
    function Day: Word;
    function Hour: Word;
    function Minute: Word;
    function Second: Word;
    function Millisecond: Word;
    /// 1 (Sunday) to 7 (Saturday).
    function DayOfWeek: Word;
    /// 1 to 366.
    function DayOfYear: Word;
    /// The date with the time 0:00.
    function DatePart: TDate;
    /// The time of day without the date.
    function TimePart: TTime;
    /// The value moved by `N` years, back when it is negative. February 29 becomes February 28 in
    /// a year without it. Raises `ERangeError` outside the years 1 to 9999, as the other `Add`
    /// methods do.
    function AddYears(N: Integer): TDateTime;
    /// The value moved by `N` months, back when it is negative. A day the month does not have
    /// becomes its last day.
    function AddMonths(N: Integer): TDateTime;
    function AddDays(N: Integer): TDateTime;
    function AddHours(N: Int64): TDateTime;
    function AddMinutes(N: Int64): TDateTime;
    function AddSeconds(N: Int64): TDateTime;
    function AddMilliseconds(N: Int64): TDateTime;
    /// The time from `Value` to this one, negative when `Value` is later. The operator `-` gives
    /// the days as a `Double` instead.
    function Subtract(const Value: TDateTime): TTimeSpan;
    /// ISO 8601: `yyyy-mm-ddThh:nn:ss`, with `.zzz` when the milliseconds are not 0. `Parse` reads
    /// it back.
    function ToString: string; overload;
    /// The value in a format of `FormatDateTime`.
    function ToString(const Format: string): string; overload;
  end;
