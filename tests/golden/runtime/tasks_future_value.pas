program TasksFutureValue;

// IFuture<T>.Value waits for the task and gives its result; Status and IsDone do not wait
// (docs/spec/stdlib/Puy.Tasks/README.md 3). Captured variables are shared with the task, and
// the task holds the function it was given until it has run (docs/spec/tasks.md 4).

uses
  System.SysUtils, Puy.Tasks;

function StatusName(S: TTaskStatus): string;
begin
  case S of
    TTaskStatus.Running: Result := 'Running';
    TTaskStatus.Completed: Result := 'Completed';
    TTaskStatus.Failed: Result := 'Failed';
  else
    Result := 'Canceled';
  end;
end;

begin
  var Counter := 0;
  var F := TTask.Future<Integer>(
    function: Integer
    begin
      Inc(Counter);
      TTask.Yield;
      Result := Counter * 10;
    end);
  WriteLn('before: ', StatusName(F.Status), ' ', F.IsDone, ' ', Counter);
  Counter := 4;
  WriteLn('value: ', F.Value);
  WriteLn('after: ', StatusName(F.Status), ' ', F.IsDone);
  WriteLn('again: ', F.Value);

  var S := TTask.Detached<string>(function: string begin Result := 'detached' end);
  WriteLn(S.Value);

  var P := TTask.Detached(procedure begin WriteLn('procedure') end);
  P.Wait;
  WriteLn(StatusName(P.Status));

  // A future of a managed type
  var L := TTask.Future<TArray<Integer>>(function: TArray<Integer> begin Result := [1, 2, 3] end);
  WriteLn(Length(L.Value));

  try
    TTask.Future<Integer>(nil);
  except
    on E: EArgumentNilException do
      WriteLn(E.ClassName, ': ', E.Message);
  end;
end.
