// puy-test: clock=1795178096789123456, tz=Asia/Tokyo
program TimeZoneLocalSetZone;

// TTestClock.SetLocalZone changes the zone TTimeZone.Local gives from then on; an instance
// taken before stays the zone it was.

uses
  System.SysUtils, System.DateUtils, Puy.Testing;

begin
  var Before := TTimeZone.Local;
  TTestClock.SetLocalZone('Europe/London');
  WriteLn(Before.ID, ' ', TTimeZone.Local.ID, ' ',
    Round(TTimeZone.Local.GetUtcOffset(EncodeDate(2026, 7, 1)).TotalSeconds));
  WriteLn(FormatDateTime('yyyy-mm-dd hh:nn:ss.zzz',
    LocalTimeToUniversal(EncodeDateTime(2026, 7, 1, 12, 0, 0, 0))));
end.
