// The helper of TDateTime (docs/spec/stdlib/System.SysUtils/DateTime.md chapter 7), a part of its
// own: a file that writes TDateTime reads it, and it reads TTimeSpan of System (Subtract); a file
// that only calls Now, Sleep or the other routines of DateTime reads neither.
// The other parts of System.SysUtils write TDateTime without reading this part (the build leaves
// the type of a helper out of the refs of the other parts of its unit; docs/spec/collections.md
// 1.2), so they must not use the members of TDateTimeHelper (D.Year): call DecodeDate and the
// other routines instead, or the part fails to compile in a program that does not write
// TDateTime.

type
  // A date and time as an object (docs/spec/stdlib/System.SysUtils/DateTime.md chapter 7): the
  // members of the routines above, named as Puy names them. TDate and TTime have it too.
  TDateTimeHelper = record helper for TDateTime
    // EncodeDate with the time of EncodeTime put by ReplaceTime (the time stays inside the day
    // before 1899-12-30 too; EConvertError when one is not valid)
    class function Create(
      Year, Month, Day: Word;
      Hour: Word = 0;
      Minute: Word = 0;
      Second: Word = 0;
      Millisecond: Word = 0
    ): TDateTime; static;
    // Now and Date
    class function Now: TDateTime; static;
    class function Today: TDateTime; static;
    // StrToDateTime and TryStrToDateTime
    class function Parse(const S: string): TDateTime; static;
    class function TryParse(const S: string; out Value: TDateTime): Boolean; static;
    // The parts of DecodeDate and DecodeTime (ERangeError outside the years 1 to 9999)
    function Year: Word;
    function Month: Word;
    function Day: Word;
    function Hour: Word;
    function Minute: Word;
    function Second: Word;
    function Millisecond: Word;
    // 1 (Sunday) to 7 (Saturday), as DayOfWeek; 1 to 366
    function DayOfWeek: Word;
    function DayOfYear: Word;
    // The date with the time 0, and the time with the date 0
    function DatePart: TDate;
    function TimePart: TTime;
    // The value moved by a number of years to milliseconds (back when negative), as IncYear to
    // IncMilliSecond of System.DateUtils; ERangeError outside the years 1 to 9999
    function AddYears(N: Integer): TDateTime;
    function AddMonths(N: Integer): TDateTime;
    function AddDays(N: Integer): TDateTime;
    function AddHours(N: Int64): TDateTime;
    function AddMinutes(N: Int64): TDateTime;
    function AddSeconds(N: Int64): TDateTime;
    function AddMilliseconds(N: Int64): TDateTime;
    // Self - Value as a span, the two rounded to the millisecond (TTimeSpan.Between(Value, Self);
    // ERangeError outside the years 1 to 9999). Self - Value is the days as a Double.
    function Subtract(const Value: TDateTime): TTimeSpan;
    // ISO 8601: yyyy-mm-ddThh:nn:ss, with .zzz when the milliseconds are not 0 (ERangeError
    // outside the years 1 to 9999); and FormatDateTime(Format, Self)
    function ToString: string; overload;
    function ToString(const Format: string): string; overload;
  end;
