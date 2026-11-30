program TasksHaltInTask;

// Halt in a task other than the program task (docs/spec/tasks.md 8.2) runs the task's finally
// blocks and cancels every other task: the program task gets ECanceledError where it waits and
// unwinds <main>, running its finally blocks, and that ECanceledError is not reported; the exit
// code is Halt's.

uses
  Puy.Tasks;

begin
  var F := TTask.Future(
    procedure
    begin
      try
        WriteLn('task halts');
        Halt(3);
      finally
        WriteLn('task finally');
      end;
    end);
  try
    F.Wait;
    WriteLn('not reached');
  finally
    WriteLn('main finally');
  end;
end.
