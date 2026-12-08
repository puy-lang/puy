// ===== TLogger, TLog, Log (docs/spec/stdlib/Puy.Logging/README.md 4) =====

const
  // The operations of LogScope (docs/spec/bytecode.md 2.28).
  ScopeGet = 0;
  ScopeSet = 1;

type
  // The fields of a scope of TLog.WithFields, and the scope it is in. The task's scope is kept
  // by the isolate (LogScope) and copied to the tasks it starts.
  // The elements of the call are read into fields at the first record written in the scope:
  // most scopes (one for each request of a server) see no record.
  TLogScope = class(TRefObject)
  private
    FElements: TArray<TValue>;
    FFields: TArray<TLogField>;
  public
    Outer: TLogScope;
    function Fields: TArray<TLogField>;
  end;

function TLogScope.Fields: TArray<TLogField>;
begin
  if FElements <> nil then
  begin
    FFields := ReadFields(FElements);
    FElements := nil;
  end;
  Result := FFields;
end;

// The running task's scope (nil: none).
function CurrentScope: TLogScope;
begin
  var None: TObject := nil;
  Result := LogScope(ScopeGet, None) as TLogScope;
end;

var
  // The default logger of the isolate (made on first use).
  DefaultLogger: TLogger;

function Log: TLogger;
begin
  if DefaultLogger = nil then
    DefaultLogger := TLogger.Create;
  Result := DefaultLogger;
end;

function TLogger.IsEnabled(Level: TLogLevel): Boolean;
begin
  if FThreshold = 0 then
    FThreshold := LogThreshold(FName) + 1;
  Result := Ord(Level) + 1 >= FThreshold;
end;

// Trace .. Error look at the threshold before calling Write or WriteMsg, so a disabled record
// costs no call (they are inlined); Write checks again to stay right on its own.
procedure TLogger.Write(Level: TLogLevel; const Msg: string; const Fields: array of const);
begin
  if not IsEnabled(Level) then
    Exit;
  // The fields of the call, of Bind, then of the scopes from the inner one
  var Own := ReadFields(Fields);
  var Scope := CurrentScope;
  // Without a handler, or in one (its own records), to the writer of the log
  if (CurrentHandler = nil) or InHandler(TaskCurrent) then
  begin
    var Layout := Default(TLogLayout);
    Layout.AddFields(Own);
    Layout.AddFields(FFields);
    while Scope <> nil do
    begin
      Layout.AddFields(Scope.Fields);
      Scope := Scope.Outer;
    end;
    Layout.Finish;
    LogWrite(Ord(Level), FName, Msg, Layout.Keys, Layout.Values, Layout.Shape);
    Exit;
  end;
  var Rec := Default(TLogRecord);
  Rec.Time := CurrentTime;
  Rec.Level := Level;
  Rec.Logger := FName;
  Rec.Message := Msg;
  Rec.Fields := JoinFields(Own, FFields);
  while Scope <> nil do
  begin
    Rec.Fields := JoinFields(Rec.Fields, Scope.Fields);
    Scope := Scope.Outer;
  end;
  Rec.Task := CurrentTaskNumber;
  Rec.Isolate := IsolateInfo(1);
  Dispatch(CurrentHandler, Rec);
end;

procedure TLogger.WriteMsg(Level: TLogLevel; const Msg: string);
begin
  Write(Level, Msg, []);
end;

procedure TLogger.Trace(const Msg: string);
begin
  if IsEnabled(TLogLevel.llTrace) then
    WriteMsg(TLogLevel.llTrace, Msg);
end;

procedure TLogger.Trace(const Msg: string; const Fields: array of const);
begin
  if IsEnabled(TLogLevel.llTrace) then
    Write(TLogLevel.llTrace, Msg, Fields);
end;

procedure TLogger.Debug(const Msg: string);
begin
  if IsEnabled(TLogLevel.llDebug) then
    WriteMsg(TLogLevel.llDebug, Msg);
end;

procedure TLogger.Debug(const Msg: string; const Fields: array of const);
begin
  if IsEnabled(TLogLevel.llDebug) then
    Write(TLogLevel.llDebug, Msg, Fields);
end;

procedure TLogger.Info(const Msg: string);
begin
  if IsEnabled(TLogLevel.llInfo) then
    WriteMsg(TLogLevel.llInfo, Msg);
end;

procedure TLogger.Info(const Msg: string; const Fields: array of const);
begin
  if IsEnabled(TLogLevel.llInfo) then
    Write(TLogLevel.llInfo, Msg, Fields);
end;

procedure TLogger.Warn(const Msg: string);
begin
  if IsEnabled(TLogLevel.llWarn) then
    WriteMsg(TLogLevel.llWarn, Msg);
end;

procedure TLogger.Warn(const Msg: string; const Fields: array of const);
begin
  if IsEnabled(TLogLevel.llWarn) then
    Write(TLogLevel.llWarn, Msg, Fields);
end;

procedure TLogger.Error(const Msg: string);
begin
  if IsEnabled(TLogLevel.llError) then
    WriteMsg(TLogLevel.llError, Msg);
end;

procedure TLogger.Error(const Msg: string; const Fields: array of const);
begin
  if IsEnabled(TLogLevel.llError) then
    Write(TLogLevel.llError, Msg, Fields);
end;

function TLogger.Bind(const Fields: array of const): TLogger;
begin
  Result := TLogger.Create;
  Result.FName := FName;
  Result.FFields := JoinFields(ReadFields(Fields), FFields);
  Result.FThreshold := FThreshold;
end;

function TLogger.Logger(const Name: string): TLogger;
begin
  Result := TLogger.Create;
  if FName = '' then
    Result.FName := Name
  else if Name = '' then
    Result.FName := FName
  else
    Result.FName := FName + '.' + Name;
  Result.FFields := FFields;
end;

class function TLog.Logger(const Name: string): TLogger;
begin
  Result := Log.Logger(Name);
end;

class procedure TLog.WithFields(const Fields: array of const; const Proc: TProc);
begin
  var Outer := CurrentScope;
  var Scope := TLogScope.Create;
  Scope.FElements := Copy(Fields);
  Scope.Outer := Outer;
  LogScope(ScopeSet, Scope);
  try
    Proc();
  finally
    LogScope(ScopeSet, Outer);
  end;
end;

class procedure TLog.SetHandler(const Handler: ILogHandler);
begin
  CurrentHandler := Handler;
end;

class function TLog.Handler: ILogHandler;
begin
  if CurrentHandler = nil then
    Result := TLogSettingsHandler.Create
  else
    Result := CurrentHandler;
end;
