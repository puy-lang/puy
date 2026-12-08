// puy-test: clock=1795178096789123456, tz=Not/AZone, tz-offset=3600
program DateTimeClockZoneUnknown;

// A current time zone the bundled data lacks leaves the offset of the local time to the host's
// own (here the clock's +1, as a runtime asks the OS).

uses
  System.SysUtils;

begin
  WriteLn(FormatDateTime('yyyy-mm-dd hh:nn:ss.zzz', Now));
end.
