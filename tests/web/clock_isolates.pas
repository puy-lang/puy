program ClockIsolates;

// Every isolate of the run reads the one clock moved by hand (docs/spec/web.md 4.11): the
// timer of an isolate the root runs in turns is the run's next timer, and wakes when the driver
// advances the clock to it. An isolate frozen with TTestClock moves its own clock: its timer is
// not the run's.

uses System.SysUtils, Puy.Tasks, Puy.Isolates, Puy.Testing;

begin
  var Frozen := TIsolate.Run<string>(
    function: string
    begin
      TTestClock.Freeze;
      Sleep(300);
      Result := 'frozen isolate slept 300 ms';
    end);
  WriteLn(Frozen.Value);
  var Child := TIsolate.Run<string>(
    function: string
    begin
      Sleep(500);
      Result := 'child woke at ' + TInstant.Now.ToString;
    end);
  WriteLn('waiting');
  WriteLn(Child.Value);
end.
