// puy-test: test-ext, clock=0, mono=0, mono-step=0
program TasksVirtualClockHostWait;

// The virtual clock does not move on to the next timer while a task waits for the host
// (docs/spec/tasks.md 13): the call of the extension is done before the sleeping task wakes, at
// the time it was started.

uses
  System.SysUtils, System.Diagnostics, Puy.Tasks, Puy.Testing, TestExt;

begin
  TTestClock.Freeze;
  var SW := TStopwatch.StartNew;
  var A := TTask.Future(
    procedure
    begin
      Sleep(1000);
      WriteLn('a woke at ', SW.ElapsedMilliseconds);
    end);
  TTask.Yield;
  WriteLn('slow add ', SlowAdd(1, 2), ' at ', SW.ElapsedMilliseconds);
  A.Wait;
  WriteLn('main at ', SW.ElapsedMilliseconds);
end.
