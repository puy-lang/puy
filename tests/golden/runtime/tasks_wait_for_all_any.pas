program TasksWaitForAllAny;

// TTask.WaitForAll waits for every task and raises the first failure in the order of the
// array with the others in its Suppressed, each once; TTask.WaitForAny gives the index of the
// first task that finished, the smallest one when several had (docs/spec/tasks.md 6.2).

uses
  System.SysUtils, Puy.Tasks;

function Slow(N: Integer): Integer;
var
  I: Integer;
begin
  for I := 1 to N do
    TTask.Yield;
  Result := N;
end;

begin
  var A := TTask.Future<Integer>(function: Integer begin Result := Slow(3) end);
  var B := TTask.Future<Integer>(function: Integer begin Result := Slow(1) end);
  WriteLn('any: ', TTask.WaitForAny([A, B]));
  TTask.WaitForAll([A, B]);
  WriteLn('all: ', A.Value, ' ', B.Value);
  WriteLn('any of done ones: ', TTask.WaitForAny([A, B]));
  TTask.WaitForAll([]);

  var C := TTask.Future(procedure begin raise EInvalidOperation.Create('c failed') end);
  var D := TTask.Future(procedure begin Slow(2); raise EArgumentException.Create('d failed') end);
  try
    TTask.WaitForAll([A, D, C]);
  except
    on E: Exception do
    begin
      WriteLn(E.ClassName, ': ', E.Message);
      for var X in E.Suppressed do
        WriteLn('  suppressed ', X.ClassName, ': ', X.Message);
    end;
  end;

  // Called again (with a task given twice), each failure is attached once
  try
    TTask.WaitForAll([D, C, C]);
  except
    on E: Exception do
      WriteLn('again: ', E.Message, ', suppressed ', Length(E.Suppressed));
  end;

  // A failed task counts as finished
  var F := TTask.Future(procedure begin raise EInvalidOperation.Create('fails') end);
  var G := TTask.Future<Integer>(function: Integer begin Result := Slow(5) end);
  WriteLn('first finished: ', TTask.WaitForAny([G, F]));

  try
    TTask.WaitForAny([]);
  except
    on E: EArgumentException do
      WriteLn(E.ClassName, ': ', E.Message);
  end;
  try
    TTask.WaitForAll([A, nil]);
  except
    on E: EArgumentNilException do
      WriteLn(E.ClassName, ': ', E.Message);
  end;
  G.Wait;
end.
