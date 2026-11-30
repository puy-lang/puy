program IsolatesClock;

// An isolate started while the clock is virtual starts with a virtual clock stopped at the
// time of the start (docs/spec/isolates.md 15); from then on each isolate's clock moves on its
// own: a Sleep in the new isolate moves its clock, not the clock of the one that waits for it.

uses
  System.SysUtils, Puy.Tasks, Puy.Isolates, Puy.Testing;

begin
  TTestClock.Freeze(TInstant.FromUnixSeconds(1000000000));
  TTestClock.Advance(500);
  var F := TIsolate.Run<string>(
    function: string
    begin
      Result := TInstant.Now.ToString;
      Sleep(2000);
      Result := Result + ' ' + TInstant.Now.ToString;
    end);
  TTestClock.Advance(1000);
  WriteLn(F.Value);
  WriteLn(TInstant.Now.ToString);
end.
