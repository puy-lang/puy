// ===== TLogRecord, ILogHandler and the handlers (docs/spec/stdlib/Puy.Logging/README.md 6) =====

const
  // The operations of LogEmit (docs/spec/bytecode.md 2.28).
  EmitTask = 0;
  EmitWrite = 1;
  EmitFailed = 2;
  EmitTime = 3;
  EmitFormatJson = 4;
  FormSettings = 0;
  FormText = 1;
  FormJson = 2;

type
  // The handler of the settings of the log (TLog.Handler without one set).
  TLogSettingsHandler = class(TInterfacedObject, ILogHandler)
  public
    function Enabled(Level: TLogLevel; const Logger: string): Boolean;
    procedure Handle(const Rec: TLogRecord);
  end;

var
  // The handler of the isolate (nil: the settings of the log).
  CurrentHandler: ILogHandler;
  // The tasks running a handler's Enabled or Handle (TaskCurrent; their records go to the
  // writer of the log), and how many of the slots are used.
  HandlingTasks: TArray<Int64>;
  HandlingCount: Integer;
  // The arrays of LogEmit its operations do not read (always empty).
  NoTexts: TArray<string>;
  NoValues: TArray<TValue>;
  NoShape: TArray<Integer>;

// The running task's number, as the records give it.
function CurrentTaskNumber: Int64;
begin
  var Head: TArray<Int64> := [EmitTask];
  Result := LogEmit(Head, NoTexts, NoTexts, NoValues, NoShape, nil);
end;

// The time of the program's clock (1970-01-01 without a clock: a call of the log does not raise).
function CurrentTime: TInstant;
begin
  var Head: TArray<Int64> := [EmitTime];
  Result := TInstant.FromUnixNanos(LogEmit(Head, NoTexts, NoTexts, NoValues, NoShape, nil));
end;

// Lays out the record for writing or formatting (docs/spec/bytecode.md 2.28).
procedure PrepareRecord(
  const Rec: TLogRecord;
  Op, Form: Integer;
  out Head: TArray<Int64>;
  out Layout: TLogLayout
);
begin
  Layout := Default(TLogLayout);
  Layout.AddFields(Rec.Fields);
  Layout.Finish;
  Head := [Op, Form, Ord(Rec.Level), Rec.Time.ToUnixNanos, Rec.Task, Rec.Isolate];
end;

procedure WriteRecord(const Rec: TLogRecord; Form: Integer); forward;

// Whether the running task is in a handler.
function InHandler(Task: Int64): Boolean;
begin
  for var I := 0 to HandlingCount - 1 do
    if HandlingTasks[I] = Task then
      Exit(True);
  Result := False;
end;

procedure EnterHandler(Task: Int64);
begin
  if HandlingCount = Length(HandlingTasks) then
    SetLength(HandlingTasks, HandlingCount * 2 + 4);
  HandlingTasks[HandlingCount] := Task;
  Inc(HandlingCount);
end;

procedure LeaveHandler(Task: Int64);
begin
  for var I := HandlingCount - 1 downto 0 do
    if HandlingTasks[I] = Task then
    begin
      HandlingTasks[I] := HandlingTasks[HandlingCount - 1];
      Dec(HandlingCount);
      Exit;
    end;
end;

// Gives Rec to the handler (README 6.3): on the running task, which is marked as in a handler
// meanwhile. An exception of the handler other than a cancellation is not passed on: the record
// is written as without a handler, then W0035 with the exception.
procedure Dispatch(const Handler: ILogHandler; const Rec: TLogRecord);
begin
  var Me := TaskCurrent;
  EnterHandler(Me);
  try
    try
      if Handler.Enabled(Rec.Level, Rec.Logger) then
        Handler.Handle(Rec);
    except
      on E: Exception do
      begin
        if (E is ECanceledError) or (E is EInterrupted) then
          raise;
        WriteRecord(Rec, FormSettings);
        var Head: TArray<Int64> := [EmitFailed, Rec.Task];
        var Texts: TArray<string> := [(Handler as TObject).ClassName];
        LogEmit(Head, Texts, NoTexts, NoValues, NoShape, E);
      end;
    end;
  finally
    LeaveHandler(Me);
  end;
end;

procedure WriteRecordWithTexts(const Rec: TLogRecord; Form: Integer; const Texts: TArray<string>);
begin
  var Head: TArray<Int64>;
  var Layout: TLogLayout;
  PrepareRecord(Rec, EmitWrite, Form, Head, Layout);
  LogEmit(Head, Texts, Layout.Keys, Layout.Values, Layout.Shape, nil);
end;

procedure WriteRecord(const Rec: TLogRecord; Form: Integer);
begin
  WriteRecordWithTexts(Rec, Form, [Rec.Logger, Rec.Message]);
end;

function TLogSettingsHandler.Enabled(Level: TLogLevel; const Logger: string): Boolean;
begin
  Result := True;
end;

procedure TLogSettingsHandler.Handle(const Rec: TLogRecord);
begin
  WriteRecord(Rec, FormSettings);
end;

function TLogTextHandler.Enabled(Level: TLogLevel; const Logger: string): Boolean;
begin
  Result := True;
end;

procedure TLogTextHandler.Handle(const Rec: TLogRecord);
begin
  WriteRecord(Rec, FormText);
end;

class function TLogJsonOptions.Default: TLogJsonOptions;
begin
  Result := System.Default(TLogJsonOptions);
  Result.SchemaKey := 'schema';
  Result.TimeKey := 'time';
  Result.LevelKey := 'level';
  Result.LoggerKey := 'logger';
  Result.MessageKey := 'msg';
  Result.TaskKey := 'task';
  Result.IsolateKey := 'isolate';
  Result.LevelNames[TLogLevel.llTrace] := 'trace';
  Result.LevelNames[TLogLevel.llDebug] := 'debug';
  Result.LevelNames[TLogLevel.llInfo] := 'info';
  Result.LevelNames[TLogLevel.llWarn] := 'warn';
  Result.LevelNames[TLogLevel.llError] := 'error';
end;

function JsonTexts(const Rec: TLogRecord; const Options: TLogJsonOptions): TArray<string>;
begin
  Result := [
    Rec.Logger,
    Rec.Message,
    Options.SchemaKey,
    Options.TimeKey,
    Options.LevelKey,
    Options.LoggerKey,
    Options.MessageKey,
    Options.TaskKey,
    Options.IsolateKey,
    Options.LevelNames[TLogLevel.llTrace],
    Options.LevelNames[TLogLevel.llDebug],
    Options.LevelNames[TLogLevel.llInfo],
    Options.LevelNames[TLogLevel.llWarn],
    Options.LevelNames[TLogLevel.llError]
  ];
end;

function FormatJsonRecord(const Rec: TLogRecord; const Texts: TArray<string>): string;
begin
  var Head: TArray<Int64>;
  var Layout: TLogLayout;
  PrepareRecord(Rec, EmitFormatJson, FormJson, Head, Layout);
  Result := LogFormatJson(Head, Texts, Layout.Keys, Layout.Values, Layout.Shape, nil);
end;

function LogRecordToJson(const Rec: TLogRecord): string;
begin
  Result := FormatJsonRecord(Rec, [Rec.Logger, Rec.Message]);
end;

function LogRecordToJson(const Rec: TLogRecord; const Options: TLogJsonOptions): string;
begin
  Result := FormatJsonRecord(Rec, JsonTexts(Rec, Options));
end;

constructor TLogJsonHandler.Create;
begin
  inherited Create;
end;

constructor TLogJsonHandler.Create(const Options: TLogJsonOptions);
begin
  inherited Create;
  FHasOptions := True;
  FOptions := Options;
end;

function TLogJsonHandler.Enabled(Level: TLogLevel; const Logger: string): Boolean;
begin
  Result := True;
end;

procedure TLogJsonHandler.Handle(const Rec: TLogRecord);
begin
  if FHasOptions then
    WriteRecordWithTexts(Rec, FormJson, JsonTexts(Rec, FOptions))
  else
    WriteRecord(Rec, FormJson);
end;

function TLogCapture.Enabled(Level: TLogLevel; const Logger: string): Boolean;
begin
  Result := True;
end;

procedure TLogCapture.Handle(const Rec: TLogRecord);
begin
  if FCount = Length(FRecords) then
    SetLength(FRecords, FCount * 2 + 4);
  FRecords[FCount] := Rec;
  Inc(FCount);
end;

procedure TLogCapture.Clear;
begin
  FRecords := nil;
  FCount := 0;
end;

function TLogCapture.GetRecords: TArray<TLogRecord>;
begin
  SetLength(Result, FCount);
  for var I := 0 to FCount - 1 do
    Result[I] := FRecords[I];
end;

constructor TLogFanout.Create(const Handlers: array of ILogHandler);
begin
  inherited Create;
  SetLength(FHandlers, Length(Handlers));
  for var I := 0 to High(Handlers) do
    FHandlers[I] := Handlers[I];
end;

// Always: the handlers' own Enabled is asked once each, in Handle.
function TLogFanout.Enabled(Level: TLogLevel; const Logger: string): Boolean;
begin
  Result := True;
end;

procedure TLogFanout.Handle(const Rec: TLogRecord);
begin
  for var H in FHandlers do
    if (H <> nil) and H.Enabled(Rec.Level, Rec.Logger) then
      H.Handle(Rec);
end;
