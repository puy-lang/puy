// puy-test: clock=1795178096789123456
program TimeZoneLocalDefault;

// A host that gives neither a name nor the offsets of the current time zone leaves
// TTimeZone.Local to UTC, with IsDefault true and no name.

uses
  System.SysUtils, System.DateUtils;

begin
  var Local := TTimeZone.Local;
  WriteLn('[', Local.ID, '] ', Local.IsDefault, ' ', Local.DisplayName, ' ', Local.Abbreviation);
  WriteLn(FormatDateTime('yyyy-mm-dd hh:nn:ss.zzz',
    LocalTimeToUniversal(EncodeDateTime(2026, 7, 1, 12, 0, 0, 0))));
  WriteLn(Local.IsDefault, ' ', TTimeZone.Utc.IsDefault, ' ', Local = TTimeZone.Utc);
end.
