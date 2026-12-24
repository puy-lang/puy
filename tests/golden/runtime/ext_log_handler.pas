// puy-test: test-ext
program ExtLogHandler;

// The records an extension writes go to the handler of the isolate as those of Puy.Logging do
// (docs/spec/stdlib/Puy.Logging/README.md 6.5): with the fields of the scope, before the result of
// the function, whether it returns, fails, calls back or waits. The handler may wait, too, except
// in front of a callback.
uses
  System.SysUtils, Puy.Logging, Puy.Tasks, TestExt;

type
  THandler = class(TInterfacedObject, ILogHandler)
  public
    Wait: Boolean;
    function Enabled(Level: TLogLevel; const Logger: string): Boolean;
    procedure Handle(const Rec: TLogRecord);
  end;

function THandler.Enabled(Level: TLogLevel; const Logger: string): Boolean;
begin
  Result := Logger = 'test.ext';
end;

procedure Show(const Prefix: string; const Fields: TArray<TLogField>);
begin
  for var F in Fields do
    if F.IsGroup then
      Show(Prefix + F.Key + '.', F.Value.AsType<TArray<TLogField>>)
    else
      Write(' ', Prefix, F.Key, '=', F.Value.ToString);
end;

procedure THandler.Handle(const Rec: TLogRecord);
begin
  if Wait then
    TTask.Yield;
  Write('[', Ord(Rec.Level), ' ', Rec.Message, ' task=', Rec.Task);
  Show('', Rec.Fields);
  WriteLn(']');
  // A record written while one is handled goes to the writer
  if Rec.Message = 'fields' then
    LogTwice(0);
end;

begin
  var Handler := THandler.Create;
  TLog.SetHandler(Handler);
  LogFields('x');
  TLog.WithFields(['request', 7], procedure
    begin
      WriteLn(LogTwice(1));
    end);
  for var Wait := False to True do
  begin
    Handler.Wait := Wait;
    try
      LogTwice(-1);
    except
      on E: ETestError do
        WriteLn(E.Message);
    end;
    WriteLn(LogThenWait(5));
  end;
  // Another task runs while the handler waits
  var F := TTask.Future<Integer>(function: Integer
    begin
      WriteLn('other task');
      Result := LogTwice(3);
    end);
  WriteLn(LogTwice(2), ' ', F.Value);
  Handler.Wait := False;
  WriteLn(LogAround(function(X: Integer): Integer
    begin
      WriteLn('called');
      Result := X;
    end));
  TLog.SetHandler(nil);
  LogTwice(0);
end.
