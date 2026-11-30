// puy-test: clock=0, mono=0, mono-step=0
program TasksSleep;

// Sleep is a wait on a timer of the isolate (docs/spec/tasks.md 2.1, 3): while a task sleeps,
// the others run, and the sleepers wake in the order of their times (those of the same time in
// the order they went to sleep). The test clock moves on to each timer instead of waiting.
// Sleep(0) goes to the end of the queue as TTask.Yield does, without moving the clock.

uses
  System.SysUtils, System.Diagnostics, Puy.Tasks;

var
  SW: TStopwatch;

function Sleeper(const Name: string; Ms: Cardinal): ITask;
begin
  Result := TTask.Future(
    procedure
    begin
      WriteLn(Name, ' sleeps ', Ms);
      Sleep(Ms);
      WriteLn(Name, ' woke at ', SW.ElapsedMilliseconds);
    end);
end;

begin
  SW := TStopwatch.StartNew;
  var A := Sleeper('a', 300);
  var B := Sleeper('b', 100);
  var C := Sleeper('c', 200);
  var D := Sleeper('d', 100);
  WriteLn('main sleeps 150');
  Sleep(150);
  WriteLn('main woke at ', SW.ElapsedMilliseconds);
  TTask.WaitForAll([A, B, C, D]);
  WriteLn('all done at ', SW.ElapsedMilliseconds);
  var E := TTask.Future(
    procedure
    begin
      WriteLn('e runs');
    end);
  Sleep(0);
  WriteLn('after sleep 0 at ', SW.ElapsedMilliseconds);
  E.Wait;
end.
