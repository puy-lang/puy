// puy-test: clock=0
program TasksDump;

// What each task does (docs/spec/tasks.md 9.3; Puy.Runtime's TTaskStats): the number of tasks
// and, for each one, its state and where it is.

uses
  System.SysUtils, Puy.Tasks, Puy.Runtime;

procedure Nap;
begin
  Sleep(1000);
end;

begin
  var A := TTask.Future(procedure begin Nap end);
  var B := TTask.Future(procedure begin A.Wait end);
  var C := TTask.Future(
    procedure
    begin
      TTask.Group(procedure(G: TTaskGroup) begin G.Future(procedure begin Nap end) end);
    end);
  TTask.Yield;
  TTask.Yield;
  WriteLn(TTaskStats.TaskCount, ' tasks');
  Write(TTaskStats.Dump);
  A.Cancel;
  C.Cancel;
  try
    TTask.WaitForAll([A, B, C]);
  except
    on E: ECanceledError do
      WriteLn('canceled, suppressed ', Length(E.Suppressed));
  end;
end.
