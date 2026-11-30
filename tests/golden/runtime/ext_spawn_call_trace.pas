// puy-test: test-ext, clock=0
program ExtSpawnCallTrace;

// An exception a task started by an extension does not handle comes back through the future;
// raised again by the extension, its stack trace shows the frames of the task, the task boundary,
// and the frames that called the extension (docs/spec/extensions.md 5.7, docs/spec/tasks.md 4).

uses
  Puy.Tasks, TestExt;

function Fails(X: Integer): Integer;
begin
  TTask.Yield;
  raise ETestError.Create('deep in the task');
end;

procedure Run;
begin
  SpawnApply(Fails, 1);
end;

begin
  Run;
end.
