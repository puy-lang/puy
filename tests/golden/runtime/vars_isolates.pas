// puy-test: variable-dump, skip-web
// The values go with an exception out of an isolate, those of the 16 innermost and 16 outermost
// frames only. `StackTrace` and the warning of an exception never retrieved (which goes to the log)
// have none.
program vars_isolates;

{$WARN unused-variable OFF}

uses
  System.SysUtils, Puy.Tasks, Puy.Isolates;

procedure Deep(N: Integer);
begin
  if N = 0 then
    raise ERangeError.Create('deep')
  else
    Deep(N - 1);
end;

procedure Forgotten(Secret: Integer);
begin
  raise EInvalidOperation.Create('nobody asks');
end;

procedure Await(Levels: Integer);
var
  F: IFuture<Integer>;
begin
  F := TIsolate.Run<Integer>(
    function: Integer
    begin
      Deep(Levels);
      Result := Levels;
    end);
  try
    WriteLn(F.Value);
  except
    on E: Exception do
      WriteLn(E.StackTrace);
  end;
  WriteLn(F.Value);
end;

begin
  TTask.Future(
    procedure
    begin
      Forgotten(42);
    end);
  TTask.Yield;
  Await(40);
end.
