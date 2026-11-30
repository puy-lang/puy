// puy-test: test-ext, clock=0
program ExtSpawnCallHalt;

// Halt in a task an extension started ends the task as Halt in any task does
// (docs/spec/tasks.md 8.2): every other task is canceled, the program task among them, and the
// exit code is Halt's.

uses
  Puy.Tasks, TestExt;

begin
  try
    SpawnApply(
      function(X: Integer): Integer
      begin
        WriteLn('task halts');
        Halt(3);
      end, 1);
    WriteLn('not reached');
  finally
    WriteLn('main finally');
  end;
end.
