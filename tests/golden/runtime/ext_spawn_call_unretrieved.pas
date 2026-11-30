// puy-test: test-ext, clock=0
program ExtSpawnCallUnretrieved;

// The exception of a task an extension started that its future never gave out warns (W0030;
// docs/spec/tasks.md 10.2): a detached task whose future was dropped, warned as the task ends.
// Where the task was started shows as the function alone (the VM does not know the build).

uses
  System.SysUtils, Puy.Tasks, TestExt;

procedure Start;
begin
  SpawnDetachedProc(
    procedure(X: Integer)
    begin
      TTask.Yield;
      raise EInvalidOperation.CreateFmt('lost %d', [X]);
    end, 1);
end;

begin
  Start;
  Sleep(10);
  WriteLn('main ends');
end.
