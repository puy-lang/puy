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

// ----- The records of extensions (docs/spec/stdlib/Puy.Logging/README.md 6.5) -----

const
  // The operations of LogEmit on them (docs/spec/bytecode.md 2.28).
  EmitExtHook = 5;
  EmitExtNext = 6;
  EmitExtInt = 7;
  EmitExtText = 8;
  // The operation of LogScope for the scope of the record being read.
  ScopeOfRecord = 2;

var
  // Whether the records of extensions go through WriteExtensionRecords.
  ExtensionHook: Boolean;
  // The end of WriteExtensionRecords (always empty).
  NoHead: TArray<Int64>;

// An operation of LogEmit on the records of extensions.
function EmitExtension(Op, Index: Integer): Int64;
begin
  var Head: TArray<Int64> := [Op, Index];
  Result := LogEmit(Head, NoTexts, NoTexts, NoValues, NoShape, nil);
end;

function ExtensionText(Index: Integer): string;
begin
  var Head: TArray<Int64> := [EmitExtText, Index];
  Result := LogFormatJson(Head, NoTexts, NoTexts, NoValues, NoShape, nil);
end;

{$IFOPT R+} {$DEFINE LOG_R_ON}
  {$R-}
{$ENDIF}
// The 64 bits as they are, without the check of the range.
function AsUnsigned(Bits: Int64): UInt64;
begin
  Result := UInt64(Bits);
end;
{$IFDEF LOG_R_ON}
  {$R+} {$UNDEF LOG_R_ON}
{$ENDIF}

// Count fields of the record, the first one the entry At, which moves past them.
function ExtensionFields(var At: Integer; Count: Integer): TArray<TLogField>;
begin
  SetLength(Result, Count);
  for var I := 0 to Count - 1 do
  begin
    var Kind := EmitExtension(EmitExtInt, 5 + At * 2);
    var Bits := EmitExtension(EmitExtInt, 6 + At * 2);
    var Text := At * 2 + 3;
    Result[I].Key := ExtensionText(Text - 1);
    Inc(At);
    case Kind of
      1: Result[I].Value := Bits <> 0;
      2: Result[I].Value := Bits;
      3: Result[I].Value := AsUnsigned(Bits);
      4: Result[I].Value := BitsToDouble(AsUnsigned(Bits));
      5: Result[I].Value := ExtensionText(Text);
      6: Result[I].Value := TValue.From<TArray<TLogField>>(ExtensionFields(At, Integer(Bits)));
    end;
  end;
end;

// The record of an extension the VM is at, with the fields of the scope it was written in.
function ReadExtensionRecord: TLogRecord;
begin
  Result := Default(TLogRecord);
  Result.Level := TLogLevel(EmitExtension(EmitExtInt, 0));
  Result.Time := TInstant.FromUnixNanos(EmitExtension(EmitExtInt, 1));
  Result.Task := EmitExtension(EmitExtInt, 2);
  Result.Isolate := EmitExtension(EmitExtInt, 3);
  Result.Logger := ExtensionText(0);
  Result.Message := ExtensionText(1);
  var At := 0;
  Result.Fields := ExtensionFields(At, Integer(EmitExtension(EmitExtInt, 4)));
  var None: TObject := nil;
  var Scope := LogScope(ScopeOfRecord, None) as TLogScope;
  while Scope <> nil do
  begin
    Result.Fields := JoinFields(Result.Fields, Scope.Fields);
    Scope := Scope.Outer;
  end;
end;

// Writes the records an extension wrote, as the records of a logger are written: to the handler,
// with the fields of the scope. The VM calls it once the extension's function returned, and goes
// on with the result of the function after the LogEmit at the end, which takes no memory, whatever
// was raised before: a deadline or a cancellation that came while the handler waited raises again
// at the next wait.
procedure WriteExtensionRecords;
begin
  try
    while EmitExtension(EmitExtNext, 0) <> 0 do
    begin
      var Rec := ReadExtensionRecord;
      if (CurrentHandler = nil) or InHandler(TaskCurrent) then
        WriteRecord(Rec, FormSettings)
      else
        try
          Dispatch(CurrentHandler, Rec);
        except
          // Canceled while the handler waited
          on E: Exception do
            WriteRecord(Rec, FormSettings);
        end;
    end;
  except
    // No memory for the record: the VM writes it and those after it
    on E: Exception do
    begin
    end;
  end;
  LogEmit(NoHead, NoTexts, NoTexts, NoValues, NoShape, nil);
end;

// Has the records of extensions go through WriteExtensionRecords, from the first handler or scope
// on: a program that sets neither carries none of it.
procedure HookExtensions;
begin
  if ExtensionHook then
    Exit;
  ExtensionHook := True;
  // The call keeps the routine in the program: the operation always gives 0
  if EmitExtension(EmitExtHook, 0) <> 0 then
    WriteExtensionRecords;
end;

class function TLog.Logger(const Name: string): TLogger;
begin
  Result := Log.Logger(Name);
end;

class procedure TLog.WithFields(const Fields: array of const; const Proc: TProc);
begin
  HookExtensions;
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
  HookExtensions;
  CurrentHandler := Handler;
end;

class function TLog.Handler: ILogHandler;
begin
  if CurrentHandler = nil then
    Result := TLogSettingsHandler.Create
  else
    Result := CurrentHandler;
end;
