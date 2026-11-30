// puy-test: clock=1795178096789123456, mono=5000000000, mono-step=1500000
program TasksVirtualClock;

// On a frozen clock the timers are on the virtual monotonic clock (docs/spec/tasks.md 13): when
// no task can run and none waits for the host, the clock moves on to the first timer and wakes
// the timers of that time. TTestClock.Advance wakes the timers it reaches; the caller goes on,
// and the woken tasks run when it waits. SetNow moves the wall clock only, so it wakes no timer.

uses
  System.SysUtils, System.Diagnostics, Puy.Tasks, Puy.Testing;

var
  SW: TStopwatch;

procedure Show(const What: string);
begin
  WriteLn(What, ' at ', SW.ElapsedMilliseconds, ' ', TInstant.Now.ToString);
end;

function Sleeper(const Name: string; Ms: Cardinal): ITask;
begin
  Result := TTask.Future(
    procedure
    begin
      Sleep(Ms);
      Show(Name + ' woke');
    end);
end;

begin
  TTestClock.Freeze(TInstant.Parse('2026-11-25T09:00:00Z'));
  SW := TStopwatch.StartNew;
  var A := Sleeper('a', 1000);
  var B := Sleeper('b', 60000);
  var C := Sleeper('c', 1000);
  Sleep(10);
  Show('main woke');
  TTestClock.Advance(2000);
  Show('advanced');
  TTask.Yield;
  Show('after yield');
  TTestClock.SetNow(TInstant.Parse('2030-01-01T00:00:00Z'));
  TTask.Yield;
  Show('after set now');
  B.Wait;
  Show('after b');
  A.Wait;
  C.Wait;
end.
