// puy-test: log-time=utc
program LoggingHandlerJsonOptions;

// Both handlers use the same JSON options and preserve the record time. Only the chosen keys
// reserve names for the fixed members; the formatter also supports the default layout.

uses
  System.SysUtils, Puy.Testing, Puy.Logging;

type
  TFormatting = class(TInterfacedObject, ILogHandler)
  private
    FOptions: TLogJsonOptions;
  public
    constructor Create(const Options: TLogJsonOptions);
    function Enabled(Level: TLogLevel; const Logger: string): Boolean;
    procedure Handle(const Rec: TLogRecord);
  end;

constructor TFormatting.Create(const Options: TLogJsonOptions);
begin
  inherited Create;
  FOptions := Options;
end;

function TFormatting.Enabled(Level: TLogLevel; const Logger: string): Boolean;
begin
  Result := True;
end;

procedure TFormatting.Handle(const Rec: TLogRecord);
begin
  WriteLn(LogRecordToJson(Rec, FOptions));
  if Rec.Level = TLogLevel.llInfo then
  begin
    var Defaults := TLogJsonOptions.Default;
    Defaults.LevelNames[TLogLevel.llInfo] := '';
    var DefaultJson := LogRecordToJson(Rec);
    Assert(DefaultJson = LogRecordToJson(Rec, Defaults));
    WriteLn(DefaultJson);
  end;
end;

begin
  TTestClock.Freeze(TInstant.Parse('2026-12-04T05:06:07.250Z'));
  var Options := TLogJsonOptions.Default;
  Options.SchemaKey := '';
  Options.LevelKey := 'severity';
  Options.MessageKey := 'message';
  Options.LevelNames[TLogLevel.llTrace] := 'DEBUG';
  Options.LevelNames[TLogLevel.llDebug] := 'DEBUG';
  Options.LevelNames[TLogLevel.llInfo] := 'INFO';
  Options.LevelNames[TLogLevel.llWarn] := 'WARNING';
  Options.LevelNames[TLogLevel.llError] := 'ERROR';
  var Writer: ILogHandler := TLogJsonHandler.Create(Options);
  var Formatter: ILogHandler := TFormatting.Create(Options);
  TLog.SetHandler(TLogFanout.Create([Writer, Formatter]));
  Log.Info('ready');
  Log.Warn('retry', ['message', 'details', 'user', 'alice', 'msg', 'free', 'schema', 'custom']);
end.
