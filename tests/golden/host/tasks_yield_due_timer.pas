// puy-test: clock=0, mono=0, mono-step=1000000
program TasksYieldDueTimer;

// TTask.Yield and Sleep(0) wake the timers that are due before going to the end of the queue
// (docs/spec/tasks.md 2.1): a task whose Sleep has run out while the program task kept running
// goes first. The test clock moves 1 ms at each read (the program's and the scheduler's;
// docs/design/testing.md 3.2), so reading the stopwatch moves time on.

uses
  System.SysUtils, System.Diagnostics, Puy.Tasks;

procedure Pass(const SW: TStopwatch);
var
  I: Integer;
  T: Int64;
begin
  T := 0;
  for I := 1 to 10 do
    T := SW.ElapsedMilliseconds;
  if T < 0 then
    WriteLn(T);
end;

begin
  var SW := TStopwatch.StartNew;
  var X := TTask.Future(
    procedure
    begin
      Sleep(5);
      WriteLn('x woke');
    end);
  TTask.Yield;
  Pass(SW);
  TTask.Yield;
  WriteLn('main after yield');
  var Y := TTask.Future(
    procedure
    begin
      Sleep(5);
      WriteLn('y woke');
    end);
  Sleep(0);
  Pass(SW);
  Sleep(0);
  WriteLn('main after sleep 0');
  X.Wait;
  Y.Wait;
end.
