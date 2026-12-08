// puy-test: no-clock
program TimeZoneLocalNoClock;

// Without a clock TTimeZone.Local is UTC, with IsDefault true.

uses
  System.SysUtils, System.DateUtils;

begin
  WriteLn('[', TTimeZone.Local.ID, '] ', TTimeZone.Local.IsDefault, ' ',
    Round(TTimeZone.Local.GetUtcOffset(EncodeDate(2026, 7, 1)).TotalSeconds));
end.
