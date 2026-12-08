// puy-test: log-format=json
program LoggingHandlerJson;

// W0035 as JSON Lines (docs/spec/tasks.md 10.3): after the record, written as without a handler,
// the warning with the field `handler` and the exception (`exception`, without `stack` and
// `started`). TLogTextHandler writes text whatever the form of the settings.

uses
  System.SysUtils, Puy.Logging;

type
  TFailing = class(TInterfacedObject, ILogHandler)
  public
    function Enabled(Level: TLogLevel; const Logger: string): Boolean;
    procedure Handle(const Rec: TLogRecord);
  end;

function TFailing.Enabled(Level: TLogLevel; const Logger: string): Boolean;
begin
  Result := True;
end;

procedure TFailing.Handle(const Rec: TLogRecord);
begin
  raise EConvertError.Create('bad');
end;

begin
  TLog.SetHandler(TFailing.Create);
  Log.Logger('app').Info('kept', ['k', 1]);
  TLog.SetHandler(TLogTextHandler.Create);
  Log.Info('text', ['k', 2]);
end.
