// puy-test: clock=1795178096789123456, tz=Not/AZone, tz-offset=3600, tz-change=1774746000000000000:7200, tz-change=1792890000000000000:3600
program TimeLocalOffset;

// Puy.Time on the current time zone of the host's offsets alone (a name the data lacks):
// +01:00, +02:00 from 2026-03-29 01:00Z, +01:00 again from 2026-10-25 01:00Z. The local time of
// an instant is of the host's offset at that instant, also in the hours around the changes.

uses
  System.SysUtils, System.DateUtils, Puy.Time;

procedure Show(const S: string);
begin
  var I := TInstant.Parse(S);
  WriteLn(S, ' -> ', FormatDateTime('yyyy-mm-dd hh:nn', I.ToLocal), ' ',
    I.ToZonedString(TTimeZone.Local), ' ', I.IsDaylightTime(TTimeZone.Local));
end;

begin
  Show('2026-03-29T00:30:00Z');
  Show('2026-03-29T01:30:00Z');
  Show('2026-10-25T00:30:00Z');
  Show('2026-10-25T01:30:00Z');
  WriteLn(TInstant.FromLocal(EncodeDateTime(2026, 3, 29, 2, 30, 0, 0)).ToString);
  WriteLn(TInstant.FromLocal(EncodeDateTime(2026, 10, 25, 2, 30, 0, 0)).ToString);
end.
