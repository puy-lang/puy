program IsolateRethrowTrace;

// An exception raised in a task inside an isolate, raised again by the isolate's entry where
// it waits for the task's future, and raised again in the parent where it waits for the
// isolate's future, keeps all its parts in the order they happened (docs/spec/isolates.md 4.4,
// docs/spec/tasks.md 4): the task's frames, the task boundary, the entry's frames, the isolate
// boundary and where the parent waited, also when the parent waits in a task whose future is
// waited for in turn (a task boundary after the isolate boundary). The 32 frames are counted
// without the boundary lines: a deep recursion in the isolate leaves 16 innermost and 16
// outermost frames.

uses
  System.SysUtils, Puy.Tasks, Puy.Isolates;

procedure Fail;
begin
  raise EInvalidOperation.Create('failed in a task');
end;

procedure Deep(N: Integer);
begin
  if N = 0 then
    raise ERangeError.Create('deep')
  else
    Deep(N - 1);
end;

function WaitTask: Integer;
var
  F: IFuture<Integer>;
begin
  F := TTask.Future<Integer>(
    function: Integer
    begin
      Fail;
      Result := 0;
    end);
  Result := F.Value;
end;

function WaitDeep: Integer;
var
  F: IFuture<Integer>;
begin
  F := TTask.Future<Integer>(
    function: Integer
    begin
      Deep(40);
      Result := 0;
    end);
  Result := F.Value;
end;

procedure WaitHere(const F: IFuture<Integer>);
begin
  WriteLn(F.Value);
end;

function WaitIsolate: Integer;
begin
  Result := TIsolate.Run<Integer>(
    function: Integer
    begin
      Result := WaitTask;
    end).Value;
end;

begin
  try
    WaitHere(TIsolate.Run<Integer>(
      function: Integer
      begin
        Result := WaitDeep;
      end));
  except
    on E: ERangeError do
      WriteLn(E.StackTrace);
  end;
  WaitHere(TTask.Future<Integer>(
    function: Integer
    begin
      Result := WaitIsolate;
    end));
end.
