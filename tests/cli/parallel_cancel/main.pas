program ParallelCancel;

// Canceling the calling task cancels running chunks and raises ECanceledError without
// waiting for them to stop (docs/spec/isolates.md 17.3).

uses
  System.SysUtils, Puy.Tasks, Puy.Isolates;

function OneByOne(MaxIsolates: Integer): TParallelOptions;
begin
  Result := Default(TParallelOptions);
  Result.MaxIsolates := MaxIsolates;
  Result.ChunkSize := 1;
end;

procedure Main;
var
  Ready, Gate, Stopped: TChannel<Integer>;
  Caller: ITask;
begin
  Ready := TChannel<Integer>.Create(0);
  Gate := TChannel<Integer>.Create(0);
  Stopped := TChannel<Integer>.Create(1);
  Caller := TTask.Future(
    procedure
    begin
      TParallel.Map<Integer, Integer>([1],
        function(const X: Integer): Integer
        begin
          Ready.Send(X);
          try
            Result := Gate.Receive;
          except
            on ECanceledError do
            begin
              Stopped.Send(X);
              raise;
            end;
          end;
        end, OneByOne(1));
    end);
  WriteLn('running ', Ready.Receive);
  Caller.Cancel;
  try
    Caller.Wait;
  except
    on E: Exception do
      WriteLn(E.ClassName, ': ', E.Message);
  end;
  WriteLn('stopped ', Stopped.Receive);
end;

begin
  Main;
end.
