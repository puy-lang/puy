program ParallelExceptions;

// An exception of an item stops TParallel.Map and TParallel.For (docs/spec/isolates.md 17.3):
// the chunks not handed out yet are not, the chunks running are canceled and waited for, and
// the first exception to come is raised, made again with its class, its trace the frames in the
// isolate of the pool, the isolate boundary and where Map was called. The exceptions that come
// after it are in its Suppressed (their traces end where Map was called too), but not the
// ECanceledError of the chunks canceled. A cancellation of the calling task cancels the chunks
// running and raises without waiting for them to stop. A nil function and negative options
// raise. The last call fails outside any handler: the program ends with its exception.

uses
  System.SysUtils, Puy.Tasks, Puy.Isolates;

type
  EBadItem = class(Exception)
  public
    Item: Integer;
  end;

function Check(const X: Integer): Integer;
var
  E: EBadItem;
begin
  if X = 3 then
  begin
    E := EBadItem.Create('bad item');
    E.Item := X;
    raise E;
  end;
  Result := X;
end;

function OneByOne(MaxIsolates: Integer): TParallelOptions;
begin
  Result := Default(TParallelOptions);
  Result.MaxIsolates := MaxIsolates;
  Result.ChunkSize := 1;
end;

procedure Main;
var
  Ran: TChannel<Integer>;
  Ready, Gate, Stopped: TChannel<Integer>;
  Caller: ITask;
  Options: TParallelOptions;
  Line: string;
begin
  // The cancellation of the calling task once the chunk runs: the chunk waiting at the gate
  // is canceled, and Map raises ECanceledError at once; the chunk tells it stopped (before the
  // program ends, which would warn of an isolate still running)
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

  // One isolate: the items after the failure are not handed out
  Ran := TChannel<Integer>.Create(10);
  try
    TParallel.Map<Integer, Integer>([1, 2, 3, 4, 5],
      function(const X: Integer): Integer
      begin
        Ran.Send(X);
        Result := Check(X);
      end, OneByOne(1));
  except
    on E: EBadItem do
      WriteLn(E.ClassName, ': ', E.Message, ' ', E.Item, ' suppressed ', Length(E.Suppressed));
  end;
  Ran.Close;
  Line := 'ran';
  for var X in Ran do
    Line := Line + ' ' + IntToStr(X);
  WriteLn(Line);

  // Two isolates: item 1 waits at the gate when item 0 fails; canceled, it raises another
  // exception, which goes into Suppressed
  Ready := TChannel<Integer>.Create(0);
  Gate := TChannel<Integer>.Create(0);
  try
    TParallel.Map<Integer, Integer>([0, 1],
      function(const X: Integer): Integer
      begin
        if X = 0 then
        begin
          Ready.Receive;
          raise EArgumentException.Create('first');
        end;
        Ready.Send(1);
        try
          Result := Gate.Receive;
        except
          on ECanceledError do
            raise EInvalidOperation.Create('second, after the cancellation');
        end;
      end, OneByOne(2));
  except
    on E: Exception do
    begin
      WriteLn(E.ClassName, ': ', E.Message);
      for var S in E.Suppressed do
      begin
        WriteLn('  suppressed ', S.ClassName, ': ', S.Message);
        WriteLn(S.StackTrace);
      end;
    end;
  end;

  // Canceled and stopping quietly: not in Suppressed
  Ready := TChannel<Integer>.Create(0);
  Gate := TChannel<Integer>.Create(0);
  try
    TParallel.&For(0, 1,
      procedure(const I: Integer)
      begin
        if I = 0 then
        begin
          Ready.Receive;
          raise EArgumentException.Create('only');
        end;
        Ready.Send(1);
        Gate.Receive;
      end, OneByOne(2));
  except
    on E: Exception do
      WriteLn(E.ClassName, ': ', E.Message, ' suppressed ', Length(E.Suppressed));
  end;

  try
    TParallel.Map<Integer, Integer>([1], nil);
  except
    on E: Exception do
      WriteLn(E.ClassName, ': ', E.Message);
  end;
  try
    TParallel.&For(1, 2, nil);
  except
    on E: Exception do
      WriteLn(E.ClassName, ': ', E.Message);
  end;
  try
    TParallel.&For(1, 2,
      procedure(const I: Integer)
      begin
      end, OneByOne(-1));
  except
    on E: Exception do
      WriteLn(E.ClassName, ': ', E.Message);
  end;
  Options := Default(TParallelOptions);
  Options.ChunkSize := -2;
  try
    TParallel.Map<Integer, Integer>([1], Check, Options);
  except
    on E: Exception do
      WriteLn(E.ClassName, ': ', E.Message);
  end;
end;

procedure Last;
begin
  TParallel.Map<Integer, Integer>([1, 2, 3], Check, OneByOne(1));
end;

begin
  Main;
  Last;
end.
