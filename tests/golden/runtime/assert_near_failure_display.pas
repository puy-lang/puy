// AssertNear shows all the numbers in a failed comparison using Assert's display rules.
program AssertNearFailureDisplay;
uses System.SysUtils, Puy.Testing;

begin
  try
    AssertNear(3, 1e20, 0.5);
  except
    on E: EAssertionFailed do
      WriteLn(E.Message);
  end;
end.
