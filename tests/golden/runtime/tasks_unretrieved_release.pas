// puy-test: clock=0, release
program TasksUnretrievedRelease;

// In a release build, W0030 shows only the function that started the task
// (docs/spec/tasks.md 10.2).

uses
  System.SysUtils, Puy.Tasks;

procedure Start;
begin
  var F := TTask.Future(procedure begin raise EInvalidOperation.Create('lost') end);
  TTask.Yield;
end;

begin
  Start;
end.
