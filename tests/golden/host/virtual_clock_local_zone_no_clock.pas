// puy-test: no-clock, absent=unsupported
program VirtualClockLocalZoneNoClock;

// Without a clock, TTestClock.SetLocalZone raises ENotSupportedException as Now does: there is
// no local time to set the zone of.

uses
  System.SysUtils, Puy.Testing;

begin
  try
    TTestClock.SetLocalZone('Asia/Tokyo');
  except
    on E: ENotSupportedException do
      WriteLn(E.ClassName, ': ', E.Message);
  end;
end.
