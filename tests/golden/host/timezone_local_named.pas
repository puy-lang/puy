// puy-test: clock=1795178096789123456, tz=America/New_York
program TimeZoneLocalNamed;

// With the current time zone named (tz=), TTimeZone.Local is the zone of the bundled data of
// that name (the same instance as FromName), and the conversions to and from the local time
// follow it. The members without a time take the local time now (2026-11-20).

uses
  System.SysUtils, System.DateUtils;

function Stamp(const D: TDateTime): string;
begin
  Result := FormatDateTime('yyyy-mm-dd hh:nn:ss.zzz', D);
end;

begin
  var Local := TTimeZone.Local;
  WriteLn(Local.ID, ' ', Local.Name, ' ', Local.IsDefault, ' ',
    Local = TTimeZone.FromName('America/New_York'), ' ', Local = TTimeZone.Local);
  WriteLn(Local.DisplayName, ' ', Local.Abbreviation, ' ', Round(Local.UtcOffset.TotalSeconds));
  WriteLn(Stamp(LocalTimeToUniversal(EncodeDateTime(2026, 7, 1, 12, 0, 0, 0))));
  WriteLn(Stamp(UniversalTimeToLocal(EncodeDateTime(2026, 11, 1, 6, 30, 0, 0))));
  WriteLn(Stamp(Local.ToLocalTime(EncodeDateTime(2026, 11, 20, 12, 0, 0, 0))));
end.
