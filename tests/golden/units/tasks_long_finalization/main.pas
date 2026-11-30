// puy-test: clock=0
// The grace period ends with the tasks canceled at the end of <main>: a finalization section
// longer than it still runs to its end (docs/spec/tasks.md 8.1, 8.3).
program Main;

uses System.SysUtils, Puy.Tasks, LongFini;

begin
  TTask.Future(
    procedure
    begin
      try
        Sleep(100000);
      finally
        WriteLn('task canceled');
      end;
    end);
  WriteLn('main ends');
end.
