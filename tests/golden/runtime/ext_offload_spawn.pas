// puy-test: native-only, test-ext, clock=0
program ExtOffloadSpawn;

// A job handed out after a task was started runs on another thread, since the task can run
// meanwhile (docs/spec/extensions.md 5.8). A call abandoned with the future of a task it did not
// look at yet is dropped at the end of the program.
uses System.SysUtils, Puy.Tasks, TestExt.Offload;

function Twice(X: Integer): Integer;
begin
  Result := 2 * X;
end;

begin
  WriteLn(SpawnThenOffload(Twice, False));
  WriteLn(SpawnThenOffload(Twice, True));
  try
    TTask.WithTimeout(5,
      procedure
      begin
        OffloadThenTask(Twice, 3000);
      end);
  except
    on E: ETimeoutError do
      WriteLn(E.ClassName);
  end;
  WriteLn('main ends');
end.
