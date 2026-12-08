// puy-test: clock=1795178096789123456, tz=Asia/Tokyo
program DateTimeClockZone;

// With the current time zone named (tz=), Now takes the offset of the local time from the
// bundled time zone data: +9 in 2026, and +10 in the summer of 1950, when Japan had daylight
// saving time. TInstant.Now stays in UTC.

uses
  System.SysUtils, Puy.Testing;

begin
  WriteLn(FormatDateTime('yyyy-mm-dd hh:nn:ss.zzz', Now));
  WriteLn(TInstant.Now.ToString);
  // 1950-07-01T12:00:00Z
  TTestClock.Freeze(TInstant.FromUnixNanos(-615470400000000000));
  WriteLn(FormatDateTime('yyyy-mm-dd hh:nn:ss.zzz', Now));
end.
