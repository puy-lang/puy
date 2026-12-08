program TimeZoneToLocalTime;

// TTimeZone.ToLocalTime of the zones of the bundled data gives the local time of the instant's
// own offset, also where Delphi's rule for a program's own zones (standard time asked at the
// UTC digits) would be an hour off: a change of the offset of standard time (Europe/Moscow 2011
// and 2014, Asia/Pyongyang 2018) and daylight saving time behind standard time (Europe/Dublin).

uses
  System.SysUtils, System.DateUtils;

procedure Show(const Name: string; Y, M, D, H, N: Word);
begin
  var Z := TTimeZone.FromName(Name);
  var U := EncodeDateTime(Y, M, D, H, N, 0, 0);
  WriteLn(Name, ' ', FormatDateTime('yyyy-mm-dd hh:nn', U), 'Z -> ',
    FormatDateTime('yyyy-mm-dd hh:nn', Z.ToLocalTime(U)));
end;

begin
  // +03:00 to +04:00 at 2011-03-26 23:00Z, back to +03:00 at 2014-10-25 22:00Z
  Show('Europe/Moscow', 2011, 3, 26, 22, 30);
  Show('Europe/Moscow', 2011, 3, 27, 1, 0);
  Show('Europe/Moscow', 2014, 10, 25, 21, 30);
  Show('Europe/Moscow', 2014, 10, 26, 1, 0);
  // +08:30 to +09:00 at 2018-05-04 15:00Z
  Show('Asia/Pyongyang', 2018, 5, 4, 14, 30);
  Show('Asia/Pyongyang', 2018, 5, 4, 15, 30);
  Show('Asia/Pyongyang', 2018, 5, 4, 20, 0);
  // GMT (daylight saving time of the data) to IST at 2026-03-29 01:00Z, back at 2026-10-25 01:00Z
  Show('Europe/Dublin', 2026, 3, 29, 0, 30);
  Show('Europe/Dublin', 2026, 3, 29, 1, 30);
  Show('Europe/Dublin', 2026, 10, 25, 0, 30);
  Show('Europe/Dublin', 2026, 10, 25, 1, 30);
end.
