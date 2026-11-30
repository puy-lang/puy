program TasksLentElement;

// A task waiting with an array element passed to a var parameter keeps it lent: another task
// that reads, writes or passes the element raises EAliasError, as one task touching an element
// lent to a call in progress does (docs/spec/tasks.md 2.3). The waiting task's var parameter
// still names the element: its write after the wait lands in the array.

uses
  System.SysUtils, Puy.Tasks;

var
  Values: TArray<Integer>;

procedure SetLater(var X: Integer);
begin
  TTask.Yield;
  X := 42;
end;

procedure Bump(var X: Integer);
begin
  Inc(X);
end;

begin
  Values := [1, 2, 3];
  var F := TTask.Future(procedure begin SetLater(Values[1]) end);
  TTask.Yield;
  try
    WriteLn(Values[1]);
  except
    on E: EAliasError do
      WriteLn('read: ', E.Message);
  end;
  try
    Values[1] := 7;
  except
    on E: EAliasError do
      WriteLn('write: ', E.Message);
  end;
  try
    Bump(Values[1]);
  except
    on E: EAliasError do
      WriteLn('lend: ', E.Message);
  end;
  WriteLn('other element: ', Values[0]);
  F.Wait;
  WriteLn('after: ', Values[1]);
end.
