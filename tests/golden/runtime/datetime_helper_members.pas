program DateTimeHelperMembers;

// TDateTime's helper of System.SysUtils (docs/spec/stdlib/System.SysUtils/DateTime.md chapter 7):
// Create, Parse and TryParse, the parts, DatePart and TimePart, the additions, ToString in
// ISO 8601 (the same text as DateTimeToStr and the format `c`) and with a format, and their
// errors; TDate and TTime use the helper of TDateTime.

uses
  System.SysUtils;

procedure Check(const What: string; const P: TProc);
begin
  try
    P();
    WriteLn(What, ': no exception');
  except
    on E: Exception do
      WriteLn(What, ': ', E.ClassName, ': ', E.Message);
  end;
end;

var
  D, P: TDateTime;
  Day: TDate;
  Clock: TTime;
begin
  D := TDateTime.Create(2026, 12, 2, 13, 4, 5, 6);
  WriteLn(D.ToString);
  WriteLn(D.Year, ' ', D.Month, ' ', D.Day, ' ', D.Hour, ' ', D.Minute, ' ', D.Second, ' ',
    D.Millisecond);
  WriteLn(D.DayOfWeek, ' ', DayOfWeek(D), ' ', D.DayOfYear, ' ',
    TDateTime.Create(2024, 12, 31).DayOfYear, ' ', TDateTime.Create(2026, 1, 1).DayOfYear);
  WriteLn(D.DatePart.ToString, ' ', D.TimePart.ToString);
  WriteLn(TDateTime.Create(2026, 12, 2).ToString, ' ', TDateTime.Create(1, 1, 1).ToString);

  // Before 1899-12-30 the fraction counts away from zero: -1.25 is 1899-12-29 06:00
  P := -1.25;
  WriteLn(P.ToString, ' ', P.DatePart.ToString, ' ', P.TimePart.ToString, ' ', P.Hour);
  // Create puts the time inside the day before 1899-12-30 too
  WriteLn(TDateTime.Create(1899, 12, 29, 6, 0).ToString, ' ',
    TDateTime.Create(1, 1, 1, 0, 0, 0, 1).ToString);

  // The additions
  WriteLn(D.AddYears(1).ToString, ' ', D.AddYears(-2026 + 1).ToString);
  WriteLn(TDateTime.Create(2024, 2, 29).AddYears(1).ToString, ' ',
    TDateTime.Create(2026, 1, 31).AddMonths(1).ToString, ' ', D.AddMonths(-13).ToString);
  WriteLn(D.AddDays(30).ToString, ' ', D.AddDays(-1).ToString);
  WriteLn(D.AddHours(11).ToString, ' ', D.AddMinutes(-65).ToString, ' ',
    D.AddSeconds(3600 * 24).ToString, ' ', D.AddMilliseconds(994).ToString);

  // ToString: the same text as DateTimeToStr and the format `c`, the time written at midnight
  // too, the milliseconds when not 0 (rounded to the nearest)
  WriteLn(DateTimeToStr(D) = D.ToString, ' ', FormatDateTime('c', D) = D.ToString);
  WriteLn(DateTimeToStr(D.DatePart), ' | ', FormatDateTime('c', D.DatePart));
  WriteLn(TDateTime(EncodeTime(1, 2, 3, 0) + 0.4 / MSecsPerDay).ToString, ' ',
    TDateTime(EncodeTime(1, 2, 3, 0) + 0.6 / MSecsPerDay).ToString);
  WriteLn(D.ToString('yyyy/mm/dd hh:nn'), ' ', D.ToString('dddd'));

  // Parse and TryParse read what ToString writes, a `T` or spaces between the date and the time
  WriteLn(TDateTime.Parse(D.ToString) = D, ' ', TDateTime.Parse('2026-12-02  13:04').ToString);
  WriteLn(TDateTime.TryParse('2026-12-02T13:04:05.5', P), ' ', P.ToString);
  WriteLn(TDateTime.TryParse('2026-12-02 T13:04', P), ' ', TDateTime.TryParse('2026-12-02t13:04', P),
    ' ', TDateTime.TryParse('2026-12-02T13:04Z', P), ' ', P.ToString);
  WriteLn(StrToDateTime('2026-03-07T14:05:09.045').ToString, ' ', StrToDateTime('2026-03-07').ToString);

  // TDate and TTime have the helper of TDateTime
  Day := EncodeDate(2026, 3, 7);
  Clock := EncodeTime(14, 5, 9, 0);
  WriteLn(Day.ToString, ' ', Day.Year, ' ', Clock.ToString, ' ', Clock.Hour, ' ',
    TDateTime(Day + Clock).ToString);

  // The errors
  Check('Create 2026-02-30', procedure begin TDateTime.Create(2026, 2, 30) end);
  Check('Create 24:00', procedure begin TDateTime.Create(2026, 2, 1, 24) end);
  Check('Parse', procedure begin TDateTime.Parse('2026-02-01X10:00') end);
  Check('ToString of 10000-01-01', procedure begin WriteLn(TDateTime(2958466).ToString) end);
  Check('Year of -700000', procedure begin WriteLn(TDateTime(-700000).Year) end);
  Check('AddDays past 9999', procedure begin TDateTime.Create(9999, 12, 31).AddDays(1) end);
  Check('AddMilliseconds before 1',
    procedure begin TDateTime.Create(1, 1, 1).AddMilliseconds(-1) end);
  Check('AddHours too many', procedure begin D.AddHours(High(Int64)) end);
  Check('AddYears past 9999', procedure begin D.AddYears(8000) end);
  Check('AddMonths before 1', procedure begin D.AddMonths(-2026 * 12) end);
end.
