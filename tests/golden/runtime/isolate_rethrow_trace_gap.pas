program IsolateRethrowTraceGap;

// Rethrowing from the same task future twice preserves the omitted frame count
// when both the task and isolate boundaries fall between omitted frames.

uses
  System.SysUtils, Puy.Tasks, Puy.Isolates;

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
  T: IFuture<Integer>;
begin
  T := TTask.Future<Integer>(
    function: Integer
    begin
      Result := TIsolate.Run<Integer>(
        function: Integer
        begin
          Result := Deep(39);
        end).Value;
    end);
  try
    Wait(T, 19);
  except
    on E: Exception do
      WriteLn(E.StackTrace);
  end;
  try
    Wait(T, 19);
  except
    on E: Exception do
      WriteLn(E.StackTrace);
  end;
end.
