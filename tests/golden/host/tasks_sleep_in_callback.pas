// puy-test: test-ext, clock=0, mono=0, mono-step=0
program TasksSleepInCallback;

// A callback from an extension cannot wait (docs/spec/tasks.md 3): Sleep there raises
// EInvalidOperation on the real clock. On a frozen clock it moves the clock on at once, without
// waiting, and wakes the timers it reaches, as TTestClock.Advance does.

uses
  System.SysUtils, System.Diagnostics, Puy.Tasks, Puy.Testing, TestExt;

begin
  try
    Apply(function(X: Integer): Integer
      begin
        Sleep(10);
        Result := X;
      end, 1);
  except
    on E: EInvalidOperation do
      WriteLn(E.ClassName, ': ', E.Message);
  end;
  TTestClock.Freeze;
  var SW := TStopwatch.StartNew;
  var T := TTask.Future(
    procedure
    begin
      Sleep(5);
      WriteLn('task woke at ', SW.ElapsedMilliseconds);
    end);
  TTask.Yield;
  WriteLn(Apply(function(X: Integer): Integer
    begin
      Sleep(20);
      Result := X * 2;
    end, 21), ' at ', SW.ElapsedMilliseconds);
  T.Wait;
end.
