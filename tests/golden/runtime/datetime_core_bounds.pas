program DateTimeCoreBounds;

// The milliseconds, the calendar and the text of TDateTime at the edges, through the three units
// that share them (System.SysUtils, System.DateUtils, Puy.Time): values before 1899-12-30 (the
// fraction counts away from zero), fractions that round to the next day, 23:59:59.999, the years
// 1 and 9999, and FormatDateTime with long runs of a letter and text that is not ASCII.

uses
  System.SysUtils, System.Math, System.DateUtils, Puy.Time;

const
  Full = 'yyyy-mm-dd hh:nn:ss.zzz';

procedure Show(const D: TDateTime);
var
  Y, M, Day, H, N, S, Ms: Word;
begin
  DecodeDate(D, Y, M, Day);
  DecodeTime(D, H, N, S, Ms);
  WriteLn(D:0:9, ' ', Y, '-', M, '-', Day, ' ', H, ':', N, ':', S, '.', Ms, ' dow ',
    DayOfWeek(D), ' iso ', DayOfTheWeek(D), ' doy ', DayOfTheYear(D), ' | ', DateTimeToStr(D),
    ' | ', FormatDateTime('ddd dddd mmm mmmm h:n:s.z am/pm', D));
end;

procedure Fails(const Name: string; const P: TProc);
begin
  try
    P();
    WriteLn(Name, ': no exception');
  except
    on E: Exception do
      WriteLn(Name, ': ', E.ClassName, ': ', E.Message);
  end;
end;

begin
  Show(0);
  Show(-0.5);
  Show(-1.25);
  Show(-1.999999999);
  Show(1.999999999);
  Show(0.99999999);
  Show(-0.99999999);
  Show(-693593);
  Show(-693593.75);
  Show(-693593.999999999);
  Show(2958465.999999);
  Show(EncodeDate(9999, 12, 31) + EncodeTime(23, 59, 59, 999));
  Show(EncodeDate(1, 1, 1) + EncodeTime(23, 59, 59, 999));
  Show(EncodeDate(1600, 2, 29) + EncodeTime(12, 0, 0, 1));
  Show(EncodeDateTime(1899, 12, 29, 23, 59, 59, 999));
  Show(EncodeDateTime(1800, 3, 1, 0, 0, 0, 500));

  // System.DateUtils on the same values
  var D := EncodeDateTime(1899, 12, 29, 6, 30, 0, 250);
  WriteLn(DateTimeToStr(DateOf(D)), ' ', DateTimeToStr(TimeOf(D)), ' ',
    DateTimeToStr(StartOfTheMonth(D)), ' ', DateTimeToStr(EndOfTheMonth(D)), ' ',
    DateTimeToStr(EndOfTheYear(EncodeDate(9999, 5, 1))), ' ', DateTimeToStr(StartOfTheYear(1)));
  WriteLn(MilliSecondsBetween(D, EncodeDate(1900, 1, 1)), ' ', DaysBetween(-1.25, 1.25), ' ',
    CompareDateTime(-1.25, -1.5), ' ', CompareTime(-1.25, 0.25), ' ', SameDate(-1.25, -1.75));
  WriteLn(DateTimeToStr(IncMilliSecond(EncodeDateTime(9999, 12, 31, 23, 59, 59, 998))), ' ',
    DateTimeToStr(IncDay(-0.25, 1)), ' ', DateTimeToStr(IncHour(0.25, -12)), ' ',
    DateTimeToStr(IncMonth(EncodeDateTime(1, 3, 31, 1, 2, 3, 4), -1)), ' ',
    DateTimeToStr(EncodeDateTime(1, 1, 1, 0, 0, 0, 1)));
  WriteLn(YearOf(-693593), ' ', MonthOf(2958465.5), ' ', WeekOfTheYear(EncodeDate(1, 1, 1)), ' ',
    WeekOfTheYear(EncodeDate(9999, 12, 31)), ' ', DateToISO8601(-1.25), ' ',
    DateToISO8601(EncodeDateTime(9999, 12, 31, 23, 59, 59, 999)));
  var T: TDateTime := -1.25;
  ReplaceTime(T, 0.75);
  Write(DateTimeToStr(T), ' ');
  ReplaceDate(T, 2.5);
  WriteLn(DateTimeToStr(T));

  // Puy.Time: instants before 1899-12-30 and at the ends of TInstant
  var Utc := TTimeZone.Utc;
  var Tokyo := TTimeZone.FromName('Asia/Tokyo');
  var Millis: TArray<Int64> := [-2208988800001, -2208988800000, -5000000000000, -1, 0, 999,
    -9223372036000, 9223372036000];
  for var Ms in Millis do
  begin
    var I := TInstant.FromUnixMillis(Ms);
    var L := I.ToLocal(Tokyo);
    WriteLn(Ms, ' ', FormatDateTime(Full, I.ToLocal(Utc)), ' ', FormatDateTime(Full, L), ' ',
      I.ToZonedString(Tokyo), ' ', TInstant.FromLocal(L, Tokyo).ToUnixMillis);
  end;

  // Formats: long runs, quotes left open, am/pm forms, text that is not ASCII (a pair and a
  // lone surrogate are copied as they are)
  D := EncodeDateTime(2026, 3, 7, 0, 5, 9, 45);
  WriteLn(FormatDateTime('ddddddd|mmmmm|yyy|yyyyy|y|zz|zzzz|hhh|nnn|sss|ttt|cc', D));
  WriteLn(FormatDateTime('h:mm m hh "q" m mm n:m d m', D));
  WriteLn(FormatDateTime('hh AM/PM a/p A/P ampm AmPm am/PM a|"am/pm" h', D));
  WriteLn(FormatDateTime('hh AM/PM a/p A/P ampm', D + 0.5));
  WriteLn(FormatDateTime('''am/pm'' hh "a/p" hh', D + 0.5));
  WriteLn(FormatDateTime('yyyy年m月d日（ddd） 🕐 hh時nn分 ''開いたまま', D));
  WriteLn(Length(FormatDateTime(#$D800 + 'yyyy' + #$DC00, D)), ' ', Ord(FormatDateTime(#$D800 +
    'd', D)[1]), ' [', FormatDateTime('', D), '] [', FormatDateTime('"', D), '] [',
    FormatDateTime('''''x""', D), ']');
  WriteLn(FormatDateTime('dddddd | ddddd | t | tt | c', -1.25));

  Fails('DecodeDate near the year 0', procedure
    var
      Y, M, Day: Word;
    begin
      DecodeDate(-693593.9999999999, Y, M, Day);
      WriteLn(Y, M, Day);
    end);
  Fails('FormatDateTime NaN', procedure begin FormatDateTime('yyyy', NaN) end);
  Fails('YearOf 10000', procedure begin YearOf(2958466) end);
  Fails('IncMilliSecond', procedure begin IncMilliSecond(EncodeDateTime(9999, 12, 31, 23, 59, 59, 999)) end);
  Fails('IncMonth', procedure begin IncMonth(EncodeDate(1, 1, 31), -1) end);
end.
