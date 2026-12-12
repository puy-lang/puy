// The members of TDateTimeHelper (TDateTimeHelper.Interface.inc), over the routines of the part
// System.SysUtils/DateTime.

{ TDateTimeHelper }

class function TDateTimeHelper.Create(
  Year, Month, Day: Word;
  Hour: Word;
  Minute: Word;
  Second: Word;
  Millisecond: Word
): TDateTime;
begin
  // ReplaceTime keeps the time inside the day before 1899-12-30 too, where the fraction counts
  // away from zero (the same as EncodeDateTime of System.DateUtils)
  Result := EncodeDate(Year, Month, Day);
  ReplaceTime(Result, EncodeTime(Hour, Minute, Second, Millisecond));
end;

class function TDateTimeHelper.Now: TDateTime;
begin
  // The global Now (unqualified, the name would be this member)
  Result := System.SysUtils.Now;
end;

class function TDateTimeHelper.Today: TDateTime;
begin
  Result := System.SysUtils.Date;
end;

class function TDateTimeHelper.Parse(const S: string): TDateTime;
begin
  Result := StrToDateTime(S);
end;

class function TDateTimeHelper.TryParse(const S: string; out Value: TDateTime): Boolean;
begin
  Result := TryStrToDateTime(S, Value);
end;

function TDateTimeHelper.Year: Word;
begin
  Result := DtDigits(Self) div DtYearPlace;
end;

function TDateTimeHelper.Month: Word;
begin
  Result := DtDigits(Self) div DtMonthPlace mod 100;
end;

function TDateTimeHelper.Day: Word;
begin
  Result := DtDigits(Self) div DtDayPlace mod 100;
end;

function TDateTimeHelper.Hour: Word;
begin
  Result := DtDigits(Self) div DtHourPlace mod 100;
end;

function TDateTimeHelper.Minute: Word;
begin
  Result := DtDigits(Self) div DtMinutePlace mod 100;
end;

function TDateTimeHelper.Second: Word;
begin
  Result := DtDigits(Self) div DtSecondPlace mod 100;
end;

function TDateTimeHelper.Millisecond: Word;
begin
  Result := DtDigits(Self) div DtMillisecondPlace mod 1000;
end;

function TDateTimeHelper.DayOfWeek: Word;
begin
  Result := System.SysUtils.DayOfWeek(Self);
end;

function TDateTimeHelper.DayOfYear: Word;
begin
  var Days := DtFloorDiv(DtToMillis(Self), MSecsPerDay);
  Result := Days - DaysOfDate(Year, 1, 1) + 1;
end;

function TDateTimeHelper.DatePart: TDate;
begin
  Result := DtFloorDiv(DtToMillis(Self), MSecsPerDay);
end;

function TDateTimeHelper.TimePart: TTime;
begin
  var Millis := DtToMillis(Self);
  Result := (Millis - DtFloorDiv(Millis, MSecsPerDay) * MSecsPerDay) / MSecsPerDay;
end;

function TDateTimeHelper.AddYears(N: Integer): TDateTime;
begin
  // More than 9999 years is out of the range anyway; IncMonth then says so
  var Years := N;
  if Years > 10000 then
    Years := 10000
  else if Years < -10000 then
    Years := -10000;
  Result := IncMonth(Self, Years * 12);
end;

function TDateTimeHelper.AddMonths(N: Integer): TDateTime;
begin
  Result := IncMonth(Self, N);
end;

function TDateTimeHelper.AddDays(N: Integer): TDateTime;
begin
  Result := DtAddMillis(Self, N, MSecsPerDay);
end;

function TDateTimeHelper.AddHours(N: Int64): TDateTime;
begin
  Result := DtAddMillis(Self, N, DtMillisPerHour);
end;

function TDateTimeHelper.AddMinutes(N: Int64): TDateTime;
begin
  Result := DtAddMillis(Self, N, DtMillisPerMinute);
end;

function TDateTimeHelper.AddSeconds(N: Int64): TDateTime;
begin
  Result := DtAddMillis(Self, N, MSecsPerSec);
end;

function TDateTimeHelper.AddMilliseconds(N: Int64): TDateTime;
begin
  Result := DtAddMillis(Self, N, 1);
end;

function TDateTimeHelper.Subtract(const Value: TDateTime): TTimeSpan;
begin
  Result := TTimeSpan.Between(Value, Self);
end;

function TDateTimeHelper.ToString: string;
begin
  Result := IsoTextOfMillis(DtToMillis(Self));
end;

function TDateTimeHelper.ToString(const Format: string): string;
begin
  Result := FormatDateTime(Format, Self);
end;
