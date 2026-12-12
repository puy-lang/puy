// Dates and times as TDateTime (docs/spec/stdlib/System.SysUtils/DateTime.md). Every routine
// goes through the milliseconds since 1899-12-30 (DtToMillis / DtFromMillis), so that a value is
// rounded to the millisecond once and in one way. The calendar is the proleptic Gregorian one.
// The rounding, the calendar and FormatDateTime's text are System.SysUtils.Native's
// (MillisOfDateTime, PackedPartsOfMillis, DaysOfDate, FormatMillis, ...), which
// System.DateUtils and Puy.Time use too (MillisOfDateTime also tells a value out of the range);
// the exceptions are here.
// (System's TInstant has its own copy of the calendar: System does not see this unit.)

const
  // The fixed formats (requirements §5.11) that DateToStr, TimeToStr and StrToDate and the
  // others use; FormatMillis has the others
  DtShortDateFormat = 'yyyy-mm-dd';
  DtLongTimeFormat = 'hh:nn:ss';
  DtDateSeparator = '-';
  DtTimeSeparator = ':';
  // The milliseconds from 1899-12-30 of 0001-01-01 and of 10000-01-01
  DtMinMillis = -59926435200000;
  DtEndMillis = 255611462400000;
  DtMillisPerHour = 3600000;
  DtMillisPerMinute = 60000;
  // What MillisOfDateTime gives for a value outside the years 1 to 9999 (and for NaN)
  DtOutOfRange: Int64 = Low(Int64);
  // The places of the parts in the digits yyyymmddhhnnsszzzw of PackedPartsOfMillis: a part is
  // Digits div its place mod 100 (the year: Digits div DtYearPlace; the millisecond: Digits div
  // DtMillisecondPlace mod 1000; the day of the week, 1 to 7: Digits mod 10)
  DtYearPlace: Int64 = 100000000000000;
  DtMonthPlace: Int64 = 1000000000000;
  DtDayPlace: Int64 = 10000000000;
  DtHourPlace: Int64 = 100000000;
  DtMinutePlace: Int64 = 1000000;
  DtSecondPlace: Int64 = 10000;
  DtMillisecondPlace: Int64 = 10;

// A div B rounded toward minus infinity (B > 0).
function DtFloorDiv(const A, B: Int64): Int64;
begin
  Result := A div B;
  if (A mod B) < 0 then
    Dec(Result);
end;

// The milliseconds from 1899-12-30 of a TDateTime (before that day the fraction counts away
// from zero: -1.25 is 1899-12-29 06:00), rounded to the millisecond. ERangeError outside the
// years 1 to 9999 (and for NaN). TTimeSpan's operators with TDateTime (System) raise the same
// text and that of DtAddMillis: keep them the same.
function DtToMillis(const DateTime: TDateTime): Int64;
begin
  Result := MillisOfDateTime(DateTime);
  if Result = DtOutOfRange then
    raise ERangeError.Create(
      'TDateTime value ' + FloatToStr(DateTime) +
          ' is out of range (the years 1 to 9999)'
    );
end;

// The parts of a TDateTime as one number whose decimal digits are yyyymmddhhnnsszzzw
// (PackedPartsOfMillis; DtYearPlace and the others above take them apart).
function DtDigits(const DateTime: TDateTime): Int64;
begin
  Result := PackedPartsOfMillis(DtToMillis(DateTime));
end;

// The TDateTime of milliseconds from 1899-12-30.
function DtFromMillis(const Millis: Int64): TDateTime;
begin
  Result := DateTimeOfMillis(Millis);
end;

function DtDaysInMonth(Year, Month: Integer): Integer;
begin
  case Month of
    4, 6, 9, 11:
      Result := 30;
    2:
      if IsLeapYear(Year) then
        Result := 29
      else
        Result := 28;
  else
    Result := 31;
  end;
end;

// The local time of the host's clock in milliseconds from 1899-12-30.
function DtLocalMillis: Int64;
begin
  var Nanos := ClockNow;
  Result := DtFloorDiv(Nanos, 1000000) + Int64(LocalOffset(Nanos)) * MSecsPerSec +
      Int64(UnixDateDelta) * MSecsPerDay;
end;

function Now: TDateTime;
begin
  Result := DtFromMillis(DtLocalMillis);
end;

function Date: TDateTime;
begin
  Result := DtFloorDiv(DtLocalMillis, MSecsPerDay);
end;

function Time: TDateTime;
begin
  var Millis := DtLocalMillis;
  Result := (Millis - DtFloorDiv(Millis, MSecsPerDay) * MSecsPerDay) / MSecsPerDay;
end;

function IsLeapYear(Year: Word): Boolean;
begin
  Result := ((Year mod 4 = 0) and (Year mod 100 <> 0)) or (Year mod 400 = 0);
end;

function DayOfWeek(const DateTime: TDateTime): Word;
begin
  Result := DtDigits(DateTime) mod 10;
end;

function TryEncodeDate(Year, Month, Day: Word; out Date: TDateTime): Boolean;
begin
  Date := 0;
  Result := (Year >= 1) and (Year <= 9999) and (Month >= 1) and (Month <= 12) and (Day >= 1) and
      (Day <= DtDaysInMonth(Year, Month));
  if Result then
    Date := DaysOfDate(Year, Month, Day);
end;

function TryEncodeTime(Hour, Min, Sec, MSec: Word; out Time: TDateTime): Boolean;
begin
  Time := 0;
  Result := (Hour < HoursPerDay) and (Min < MinsPerHour) and (Sec < SecsPerMin) and
      (MSec < MSecsPerSec);
  if Result then
    Time := (((Hour * 60 + Min) * 60 + Sec) * 1000 + MSec) / MSecsPerDay;
end;

function EncodeDate(Year, Month, Day: Word): TDateTime;
begin
  if not TryEncodeDate(Year, Month, Day, Result) then
    RaiseConvertError(IntToStr(Year) + '-' + IntToStr(Month) + '-' + IntToStr(Day), 'date');
end;

function EncodeTime(Hour, Min, Sec, MSec: Word): TDateTime;
begin
  if not TryEncodeTime(Hour, Min, Sec, MSec, Result) then
    RaiseConvertError(
      IntToStr(Hour) + ':' + IntToStr(Min) + ':' + IntToStr(Sec) + '.' +
          IntToStr(MSec),
      'time'
    );
end;

procedure DecodeDate(const DateTime: TDateTime; out Year, Month, Day: Word);
begin
  var Digits := DtDigits(DateTime);
  Year := Digits div DtYearPlace;
  Month := Digits div DtMonthPlace mod 100;
  Day := Digits div DtDayPlace mod 100;
end;

procedure DecodeTime(const DateTime: TDateTime; out Hour, Min, Sec, MSec: Word);
begin
  var Digits := DtDigits(DateTime);
  Hour := Digits div DtHourPlace mod 100;
  Min := Digits div DtMinutePlace mod 100;
  Sec := Digits div DtSecondPlace mod 100;
  MSec := Digits div DtMillisecondPlace mod 1000;
end;

function DecodeDateFully(const DateTime: TDateTime; out Year, Month, Day, DOW: Word): Boolean;
begin
  DecodeDate(DateTime, Year, Month, Day);
  DOW := DayOfWeek(DateTime);
  Result := IsLeapYear(Year);
end;

procedure ReplaceDate(var DateTime: TDateTime; const NewDate: TDateTime);
begin
  var Millis := DtToMillis(DateTime);
  var InDay := Millis - DtFloorDiv(Millis, MSecsPerDay) * MSecsPerDay;
  DateTime := DtFromMillis(DtFloorDiv(DtToMillis(NewDate), MSecsPerDay) * MSecsPerDay + InDay);
end;

procedure ReplaceTime(var DateTime: TDateTime; const NewTime: TDateTime);
begin
  var Millis := DtToMillis(NewTime);
  var InDay := Millis - DtFloorDiv(Millis, MSecsPerDay) * MSecsPerDay;
  DateTime := DtFromMillis(DtFloorDiv(DtToMillis(DateTime), MSecsPerDay) * MSecsPerDay + InDay);
end;

function IncMonth(const DateTime: TDateTime; NumberOfMonths: Integer): TDateTime;
begin
  var Millis := DtToMillis(DateTime);
  var Days := DtFloorDiv(Millis, MSecsPerDay);
  var Digits := PackedPartsOfMillis(Millis);
  var Months: Int64 := Digits div DtYearPlace * 12 + (Digits div DtMonthPlace mod 100 - 1) +
      NumberOfMonths;
  var NewYear := DtFloorDiv(Months, 12);
  var NewMonth := Months - NewYear * 12 + 1;
  if (NewYear < 1) or (NewYear > 9999) then
    raise ERangeError.Create('IncMonth goes out of the years 1 to 9999');
  var NewDay: Int64 := Digits div DtDayPlace mod 100;
  if NewDay > DtDaysInMonth(NewYear, NewMonth) then
    NewDay := DtDaysInMonth(NewYear, NewMonth);
  Result := DtFromMillis(
    DaysOfDate(NewYear, NewMonth, NewDay) * MSecsPerDay +
        (Millis - Days * MSecsPerDay)
  );
end;

// DateTime moved by N * Unit_ milliseconds; ERangeError when the result is outside the years 1
// to 9999 (or does not fit in Int64 on the way). The helper's AddDays to AddMilliseconds and
// System.DateUtils's IncWeek to IncMilliSecond.
function DtAddMillis(const DateTime: TDateTime; const N, Unit_: Int64): TDateTime;
begin
  var Millis := DtToMillis(DateTime);
  // The whole range is below 2^49 milliseconds, so a larger step is out of it anyway
  if (N > (Int64(1) shl 50) div Unit_) or (N < -((Int64(1) shl 50) div Unit_)) then
    raise ERangeError.Create('the resulting date is out of range (the years 1 to 9999)');
  Millis := Millis + N * Unit_;
  if (Millis < DtMinMillis) or (Millis >= DtEndMillis) then
    raise ERangeError.Create('the resulting date is out of range (the years 1 to 9999)');
  Result := DtFromMillis(Millis);
end;

function FormatDateTime(const Format: string; const DateTime: TDateTime): string;
begin
  Result := FormatMillis(Format, DtToMillis(DateTime));
end;

function DateToStr(const DateTime: TDateTime): string;
begin
  Result := FormatDateTime(DtShortDateFormat, DateTime);
end;

function TimeToStr(const DateTime: TDateTime): string;
begin
  Result := FormatDateTime(DtLongTimeFormat, DateTime);
end;

function DateTimeToStr(const DateTime: TDateTime): string;
begin
  Result := IsoTextOfMillis(DtToMillis(DateTime));
end;

// The number of 1 to MaxDigits digits of S from I, I moved past them.
function DtReadNumber(
  const S: string;
  var I: Integer;
  MaxDigits: Integer;
  out Value: Integer
): Boolean;
begin
  Value := 0;
  var Start := I;
  while (I <= Length(S)) and (I - Start < MaxDigits) and (S[I] >= '0') and (S[I] <= '9') do
  begin
    Value := Value * 10 + (Ord(S[I]) - Ord('0'));
    Inc(I);
  end;
  Result := I > Start;
end;

// A date `Y-M-D` (a year of 1 to 4 digits, a month and a day of 1 or 2) from I, as the days
// from 1899-12-30.
function DtReadDate(const S: string; var I: Integer; out Days: Int64): Boolean;
var
  Y, M, D: Integer;
begin
  Days := 0;
  M := 0;
  D := 0;
  Result := DtReadNumber(S, I, 4, Y) and (I <= Length(S)) and (S[I] = DtDateSeparator);
  if Result then
  begin
    Inc(I);
    Result := DtReadNumber(S, I, 2, M) and (I <= Length(S)) and (S[I] = DtDateSeparator);
  end;
  if Result then
  begin
    Inc(I);
    Result := DtReadNumber(S, I, 2, D) and (Y >= 1) and (M >= 1) and (M <= 12) and (D >= 1) and
        (D <= DtDaysInMonth(Y, M));
  end;
  if Result then
    Days := DaysOfDate(Y, M, D);
end;

// A time `h:n[:s[.z]]` (1 or 2 digits each, 1 to 3 of the milliseconds) from I, as the
// milliseconds of the day.
function DtReadTime(const S: string; var I: Integer; out Millis: Int64): Boolean;
var
  H, N, Sec, Z: Integer;
begin
  Millis := 0;
  N := 0;
  Sec := 0;
  Z := 0;
  Result := DtReadNumber(S, I, 2, H) and (I <= Length(S)) and (S[I] = DtTimeSeparator);
  if Result then
  begin
    Inc(I);
    Result := DtReadNumber(S, I, 2, N);
  end;
  if Result and (I <= Length(S)) and (S[I] = DtTimeSeparator) then
  begin
    Inc(I);
    Result := DtReadNumber(S, I, 2, Sec);
    if Result and (I <= Length(S)) and (S[I] = '.') then
    begin
      Inc(I);
      var Start := I;
      Result := DtReadNumber(S, I, 3, Z);
      for var K := I - Start + 1 to 3 do
        Z := Z * 10;
    end;
  end;
  Result := Result and (H < HoursPerDay) and (N < MinsPerHour) and (Sec < SecsPerMin);
  if Result then
    Millis := ((H * 60 + N) * 60 + Sec) * 1000 + Z;
end;

function TryStrToDate(const S: string; out Value: TDateTime): Boolean;
var
  Days: Int64;
begin
  Value := 0;
  var T := Trim(S);
  var I := 1;
  Result := DtReadDate(T, I, Days) and (I > Length(T));
  if Result then
    Value := Days;
end;

function TryStrToTime(const S: string; out Value: TDateTime): Boolean;
var
  Millis: Int64;
begin
  Value := 0;
  var T := Trim(S);
  var I := 1;
  Result := DtReadTime(T, I, Millis) and (I > Length(T));
  if Result then
    Value := Millis / MSecsPerDay;
end;

function TryStrToDateTime(const S: string; out Value: TDateTime): Boolean;
var
  Days, Millis: Int64;
begin
  Value := 0;
  var T := Trim(S);
  var I := 1;
  Millis := 0;
  Result := DtReadDate(T, I, Days);
  if Result and (I <= Length(T)) then
  begin
    // One `T` (the form DateTimeToStr writes) or spaces between the date and the time
    if T[I] = 'T' then
      Inc(I)
    else
    begin
      Result := T[I] = ' ';
      while (I <= Length(T)) and (T[I] = ' ') do
        Inc(I);
    end;
    Result := Result and DtReadTime(T, I, Millis);
  end;
  Result := Result and (I > Length(T));
  if Result then
    Value := DtFromMillis(Days * MSecsPerDay + Millis);
end;

function StrToDate(const S: string): TDateTime;
begin
  if not TryStrToDate(S, Result) then
    RaiseConvertError(S, 'date');
end;

function StrToTime(const S: string): TDateTime;
begin
  if not TryStrToTime(S, Result) then
    RaiseConvertError(S, 'time');
end;

function StrToDateTime(const S: string): TDateTime;
begin
  if not TryStrToDateTime(S, Result) then
    RaiseConvertError(S, 'date and time');
end;

procedure Sleep(Milliseconds: Cardinal);
const
  // The status of ClockSleep past the range of the virtual clock (docs/spec/bytecode.md 2.22)
  SlOutOfRange = 2;
begin
  if ClockSleep(Int64(Milliseconds) * 1000000) = SlOutOfRange then
    raise ERangeError.Create(
      'Sleep(' + IntToStr(Milliseconds) +
          ') would move the virtual clock past its range'
    );
end;
