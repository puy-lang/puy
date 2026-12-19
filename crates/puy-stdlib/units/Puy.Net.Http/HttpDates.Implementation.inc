// ===== HTTP-dates (RFC 9110 5.6.7) =====

function TwoDigits(N: Integer): string;
begin
  Result := IntToStr(N);
  if N < 10 then
    Result := '0' + Result;
end;

// The names of HTTP-dates (RFC 9110 5.6.7): Day 1 is Sunday, Month 1 is January.
function HttpDayName(Day: Integer): string;
const
  Names: array[1..7] of string = ('Sun', 'Mon', 'Tue', 'Wed', 'Thu', 'Fri', 'Sat');
begin
  Result := Names[Day];
end;

function HttpMonthName(Month: Integer): string;
const
  Names: array[1..12] of string = (
    'Jan',
    'Feb',
    'Mar',
    'Apr',
    'May',
    'Jun',
    'Jul',
    'Aug',
    'Sep',
    'Oct',
    'Nov',
    'Dec'
  );
begin
  Result := Names[Month];
end;

// An instant as an IMF-fixdate (RFC 9110 5.6.7): Sun, 06 Nov 1994 08:49:37 GMT. The fraction
// of the second is dropped.
function HttpDateOf(const Instant: TInstant): string;
begin
  var Whole := TInstant.FromUnixSeconds(Instant.ToUnixSeconds);
  var Moment := Whole.ToDateTime;
  var Year: Word;
  var Month: Word;
  var Day: Word;
  DecodeDate(Moment, Year, Month, Day);
  var Seconds := Integer(((Whole.ToUnixSeconds mod 86400) + 86400) mod 86400);
  Result := HttpDayName(DayOfWeek(Moment)) + ', ' + TwoDigits(Day) + ' ' +
      HttpMonthName(Month) + ' ' + IntToStr(Year) + ' ' + TwoDigits(Seconds div 3600) + ':' +
      TwoDigits(Seconds div 60 mod 60) + ':' + TwoDigits(Seconds mod 60) + ' GMT';
end;

function DigitsAt(const S: string; Start, Count: Integer; out Value: Integer): Boolean;
begin
  Value := 0;
  if (Start < 1) or (Start + Count - 1 > Length(S)) then
    Exit(False);
  for var I := Start to Start + Count - 1 do
  begin
    if (S[I] < '0') or (S[I] > '9') then
      Exit(False);
    Value := Value * 10 + Ord(S[I]) - Ord('0');
  end;
  Result := True;
end;

function MonthAt(const S: string; Start: Integer; out Month: Integer): Boolean;
begin
  for var M := 1 to 12 do
    if Copy(S, Start, 3) = HttpMonthName(M) then
    begin
      Month := M;
      Exit(True);
    end;
  Month := 0;
  Result := False;
end;

function IsDayName(const S: string): Boolean;
begin
  for var D := 1 to 7 do
    if S = HttpDayName(D) then
      Exit(True);
  Result := False;
end;

// HH:MM:SS at Start, as seconds of the day.
function TimeAt(const S: string; Start: Integer; out Seconds: Integer): Boolean;
begin
  var H: Integer;
  var M: Integer;
  var Sec: Integer;
  Seconds := 0;
  if not (DigitsAt(S, Start, 2, H) and (Copy(S, Start + 2, 1) = ':') and
      DigitsAt(S, Start + 3, 2, M) and (Copy(S, Start + 5, 1) = ':') and
      DigitsAt(S, Start + 6, 2, Sec)) then
    Exit(False);
  if (H > 23) or (M > 59) or (Sec > 60) then
    Exit(False);
  Seconds := H * 3600 + M * 60 + Sec;
  Result := True;
end;

function UnixSecondsOf(Year, Month, Day, Seconds: Integer; out Value: Int64): Boolean;
begin
  var Date: TDateTime;
  Value := 0;
  if (Year < 1) or not TryEncodeDate(Year, Month, Day, Date) then
    Exit(False);
  Value := TInstant.FromDateTime(Date).ToUnixSeconds + Seconds;
  Result := True;
end;

// An HTTP-date in any of its three forms (IMF-fixdate, the obsolete RFC 850 form and the
// asctime form) as seconds since the UNIX epoch.
function TryParseHttpDate(const Text: string; out Value: Int64): Boolean;
const
  FiftyYears: Int64 = 1577836800; // 50 * 365.25 days in seconds
  LongDays: array[0..6] of string = (
    'Sunday',
    'Monday',
    'Tuesday',
    'Wednesday',
    'Thursday',
    'Friday',
    'Saturday'
  );
begin
  var S := Trim(Text);
  var Year: Integer;
  var Month: Integer;
  var Day: Integer;
  var Seconds: Integer;
  Value := 0;
  // Sun, 06 Nov 1994 08:49:37 GMT
  if (Length(S) = 29) and IsDayName(Copy(S, 1, 3)) and (Copy(S, 4, 2) = ', ') and
      DigitsAt(S, 6, 2, Day) and (S[8] = ' ') and MonthAt(S, 9, Month) and (S[12] = ' ') and
      DigitsAt(S, 13, 4, Year) and (S[17] = ' ') and TimeAt(S, 18, Seconds) and
      (Copy(S, 26, 4) = ' GMT') then
    Exit(UnixSecondsOf(Year, Month, Day, Seconds, Value));
  // Sun Nov  6 08:49:37 1994
  if (Length(S) = 24) and IsDayName(Copy(S, 1, 3)) and (S[4] = ' ') and MonthAt(S, 5, Month) and
      (S[8] = ' ') and (S[11] = ' ') and TimeAt(S, 12, Seconds) and (S[20] = ' ') and
      DigitsAt(S, 21, 4, Year) then
  begin
    if S[9] = ' ' then
    begin
      if not DigitsAt(S, 10, 1, Day) then
        Exit(False);
    end
    else if not DigitsAt(S, 9, 2, Day) then
      Exit(False);
    Exit(UnixSecondsOf(Year, Month, Day, Seconds, Value));
  end;
  // Sunday, 06-Nov-94 08:49:37 GMT
  var Comma := Pos(', ', S);
  if Comma = 0 then
    Exit(False);
  var Known := False;
  for var Name in LongDays do
    if Copy(S, 1, Comma - 1) = Name then
      Known := True;
  var R := Copy(S, Comma + 2, Length(S));
  if not (Known and (Length(R) = 22) and DigitsAt(R, 1, 2, Day) and (R[3] = '-') and
      MonthAt(R, 4, Month) and (R[7] = '-') and DigitsAt(R, 8, 2, Year) and (R[10] = ' ') and
      TimeAt(R, 11, Seconds) and (Copy(R, 19, 4) = ' GMT')) then
    Exit(False);
  // A two-digit year is the latest that is not more than 50 years in the future (RFC 9110
  // 5.6.7); without a clock, 70..99 are 19xx.
  if TCapabilities.Clock then
  begin
    var Limit := TInstant.Now.ToUnixSeconds + FiftyYears;
    Inc(Year, 1900);
    var Later: Int64;
    while UnixSecondsOf(Year + 100, Month, Day, Seconds, Later) and (Later <= Limit) do
      Inc(Year, 100);
  end
  else if Year >= 70 then
    Inc(Year, 1900)
  else
    Inc(Year, 2000);
  Result := UnixSecondsOf(Year, Month, Day, Seconds, Value);
end;
