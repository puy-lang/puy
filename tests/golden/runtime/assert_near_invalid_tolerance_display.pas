// AssertNear shows invalid tolerances using Assert's display rules.
program AssertNearInvalidToleranceDisplay;
uses System.SysUtils, Puy.Testing;

procedure CheckTolerance(Tolerance: Double);
begin
  try
    AssertNear(1, 1, Tolerance);
  except
    on E: EArgumentException do
      WriteLn(E.Message);
  end;
end;

begin
  CheckTolerance(-1);
  CheckTolerance(0.0 / 0.0);
end.
