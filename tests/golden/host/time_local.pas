// puy-test: clock=1795178096789123456, tz=America/New_York
program TimeLocal;

// Puy.Time without a zone uses TTimeZone.Local, here the zone of the bundled data named by the
// host (tz=): ToLocal of now (2026-11-20) and of an instant in summer, and FromLocal of a local
// time that happens twice and one that does not happen.

uses
  System.SysUtils, System.DateUtils, Puy.Time;

begin
  WriteLn(FormatDateTime('yyyy-mm-dd hh:nn:ss.zzz', TInstant.Now.ToLocal));
  WriteLn(FormatDateTime('yyyy-mm-dd hh:nn:ss.zzz',
    TInstant.Parse('2026-07-01T16:00:00Z').ToLocal));
  WriteLn(TInstant.FromLocal(EncodeDateTime(2026, 11, 1, 1, 30, 0, 0)).ToString);
  WriteLn(TInstant.FromLocal(EncodeDateTime(2026, 3, 8, 2, 30, 0, 0)).ToString);
  WriteLn(TInstant.Now.ToZonedString(TTimeZone.Local));
end.
