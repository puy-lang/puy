program TasksRethrowTraceGap;

// Rethrowing from the same task future twice preserves the omitted frame count
// when the task boundary falls between omitted frames.

uses
  System.SysUtils, Puy.Tasks;

function Deep(N: Integer): Integer;
begin
  if N = 0 then
    raise Exception.Create('deep');
  Result := Deep(N - 1) + 1;
end;

procedure Wait(const F: IFuture<Integer>; N: Integer);
begin
  if N = 0 then
    WriteLn(F.Value)
  else
    Wait(F, N - 1);
end;

var
  F: IFuture<Integer>;
begin
  F := TTask.Future<Integer>(
    function: Integer
    begin
      Result := Deep(39);
    end);
  try
    Wait(F, 19);
  except
    on E: Exception do
      WriteLn(E.StackTrace);
  end;
  try
    Wait(F, 19);
  except
    on E: Exception do
      WriteLn(E.StackTrace);
  end;
end.
