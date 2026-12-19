program Timers;

// The isolate waits for its timers with `setTimeout` (docs/design/wasm.md 4.2): tasks that sleep
// wake in the order of their deadlines, and the monotonic clock (`performance.now()`) has moved by
// at least the time slept.

uses System.SysUtils, System.Diagnostics, Puy.Tasks;

begin
  var Clock := TStopwatch.StartNew;
  var Slow := TTask.Future(
    procedure
    begin
      Sleep(60);
      WriteLn('slow');
    end);
  var Fast := TTask.Future(
    procedure
    begin
      Sleep(20);
      WriteLn('fast');
    end);
  WriteLn('waiting');
  Slow.Wait;
  Fast.Wait;
  WriteLn('slept at least 60 ms: ', Clock.ElapsedMilliseconds >= 60);
end.
