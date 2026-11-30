// puy-test: clock=0
program TasksGrace;

// A task still running when the grace period after the end of <main> is over (3 s;
// docs/spec/tasks.md 8.3): the tasks left are reported and the program ends without its
// finishing stage, its exit code 1.

uses
  System.SysUtils, Puy.Tasks;

procedure Stuck;
begin
  try
    Sleep(100000);
  finally
    Sleep(100000);
  end;
end;

begin
  TTask.Future(procedure begin Stuck end);
  TTask.Yield;
  WriteLn('main ends');
end.
