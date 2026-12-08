program LoggingHandlerFailed;

// An exception of a handler's Handle or Enabled does not reach the call of the log
// (docs/spec/stdlib/Puy.Logging/README.md 6.4): the record is written as without a handler, then
// the runtime warning W0035 `log-handler-failed` with the exception and its stack trace. A
// cancellation (ECanceledError, EInterrupted) is raised from the call as it is.

uses
  System.SysUtils, Puy.Tasks, Puy.Logging;

type
  TFailing = class(TInterfacedObject, ILogHandler)
  public
    function Enabled(Level: TLogLevel; const Logger: string): Boolean;
    procedure Handle(const Rec: TLogRecord);
  end;

function TFailing.Enabled(Level: TLogLevel; const Logger: string): Boolean;
begin
  if Logger = 'enabled' then
    raise EInvalidOperation.Create('enabled failed');
  Result := True;
end;

procedure Fail(const Msg: string);
begin
  raise EConvertError.Create(Msg);
end;

procedure TFailing.Handle(const Rec: TLogRecord);
begin
  if Rec.Message = 'canceled' then
    raise ECanceledError.Create('stop');
  if Rec.Message = 'interrupted' then
    raise EInterrupted.Create('stop');
  Fail('handle failed');
end;

begin
  TLog.SetHandler(TFailing.Create);
  Log.Info('kept', ['k', 1]);
  Log.Logger('enabled').Warn('kept too');
  TTask.Future<Integer>(
    function: Integer
    begin
      Log.Error('in a task');
      Result := 0;
    end).Value;
  WriteLn('the calls returned');
  try
    Log.Info('canceled');
  except
    on E: ECanceledError do
      WriteLn('raised: ', E.ClassName, ': ', E.Message);
  end;
  try
    Log.Info('interrupted');
  except
    on E: EInterrupted do
      WriteLn('raised: ', E.ClassName, ': ', E.Message);
  end;
  // The task is no longer in the handler after an exception
  TLog.SetHandler(TLogTextHandler.Create);
  Log.Info('after');
end.
