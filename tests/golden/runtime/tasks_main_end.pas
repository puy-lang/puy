// puy-test: clock=0
program TasksMainEnd;

// The end of <main> cancels every other task (docs/spec/tasks.md 8.1): each gets ECanceledError
// at its next wait and unwinds, running its finally blocks (which may wait); the program finishes
// once the last one has, and the ECanceledError of the canceled tasks is not reported. A task
// started after the cancellation began is canceled from the start (8.1).

uses
  System.SysUtils, Puy.Tasks;

var
  Late: string;

begin
  TTask.Future(
    procedure
    begin
      WriteLn('a 1');
      TTask.Yield;
      WriteLn('a: not reached');
    end);
  TTask.Detached(
    procedure
    begin
      try
        Sleep(100000);
      finally
        Sleep(10);
        WriteLn('b: finally after waiting');
        // Started once the tasks were canceled: canceled too, detached or not
        TTask.Detached(
          procedure
          begin
            try
              Sleep(100000);
            except
              on E: ECanceledError do
                WriteLn('d: started late, canceled');
            end;
          end);
      end;
    end);
  TTask.Future(
    procedure
    begin
      try
        Sleep(100000);
      except
        on E: ECanceledError do
          WriteLn('c: ', E.Message);
      end;
      try
        TTask.Yield;
      except
        on E: ECanceledError do
          WriteLn('c: again');
      end;
    end);
  WriteLn('main ends');
end.
