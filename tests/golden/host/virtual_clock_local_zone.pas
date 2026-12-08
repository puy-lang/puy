// puy-test: clock=1795178096789123456, tz-offset=3600
program VirtualClockLocalZone;

// TTestClock.SetLocalZone makes the isolate's current time zone a zone of the bundled data, on
// the real clock or the virtual one: Now follows its daylight saving time. A name the data lacks
// (names are case-sensitive) raises EArgumentException and leaves the zone as it was.

uses
  System.SysUtils, Puy.Testing;

procedure Show(const Step: string);
begin
  WriteLn(Step, ': ', FormatDateTime('yyyy-mm-dd hh:nn:ss', Now));
end;

procedure TrySet(const Name: string);
begin
  try
    TTestClock.SetLocalZone(Name);
    WriteLn(Name, ': set');
  except
    on E: EArgumentException do
      WriteLn(E.ClassName, ': ', E.Message);
  end;
end;

begin
  Show('host');
  TTestClock.SetLocalZone('Asia/Tokyo');
  Show('Asia/Tokyo');
  TTestClock.SetLocalZone('America/New_York');
  Show('America/New_York');
  TTestClock.Freeze(TInstant.Parse('2026-07-15T12:00:00Z'));
  Show('July');
  TrySet('america/new_york');
  TrySet('');
  Show('still');
  TrySet('Europe/Paris');
  Show('Europe/Paris');
end.
