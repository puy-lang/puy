program TasksFutureException;

// An exception a task ends with stays in its future: Value and Wait raise the same object each
// time, with the frames of the task, the task boundary and the frames of the last wait in its
// stack trace (docs/spec/tasks.md 4). The program does not stop when a task fails.

uses
  System.SysUtils, Puy.Tasks;

function Parse(const S: string): Integer;
begin
  Result := StrToInt(S);
end;

procedure Show(const F: IFuture<Integer>);
begin
  WriteLn(F.Value);
end;

begin
  var F := TTask.Future<Integer>(function: Integer begin Result := Parse('x') end);
  var First: Exception := nil;
  try
    Show(F);
  except
    on E: EConvertError do
    begin
      First := E;
      WriteLn(E.ClassName, ': ', E.Message);
      WriteLn(E.StackTrace);
    end;
  end;
  try
    F.Wait;
  except
    on E: Exception do
    begin
      WriteLn('same object: ', E = First);
      WriteLn(E.StackTrace);
    end;
  end;
  WriteLn('failed: ', F.Status = TTaskStatus.Failed, ', done: ', F.IsDone);
  WriteLn(F.Value);
end.
