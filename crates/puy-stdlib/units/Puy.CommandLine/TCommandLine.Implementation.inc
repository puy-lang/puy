const
  // What the command line holds (docs/spec/stdlib/Puy.Serialization/README.md 7.3): repeated
  // values and values that may be absent, no nested objects or maps
  CommandLineShapes = [TSerialShape.ssArray, TSerialShape.ssNull];

class function TCommandLine.Arguments: TArray<string>;
begin
  SetLength(Result, ParamCount);
  for var I := 1 to ParamCount do
    Result[I - 1] := ParamStr(I);
end;

// Reads the value the help shows the defaults of (Initial, or the value made from no
// arguments) and writes it with W; an instance made here is freed.
class procedure TCommandLine.Defaults<T>(
  const R: TSerialReader;
  const W: TSerialWriter;
  const Initial: T;
  HasInitial: Boolean
);
begin
  var V := System.Default(T);
  if HasInitial then
    V := Initial;
  try
    SerialRead<T>(R, V, CommandLineShapes);
  except
    on ESerializationError do
    begin
      // The errors are those the reader recorded
    end;
  end;
  try
    SerialWrite<T>(W, V, CommandLineShapes);
  finally
    if not (HasInitial and SameInstance(V, Initial)) and not IsRefCountedObject(V) then
      FreeIfClass(V);
  end;
end;

class function TCommandLine.Run<T>(
  const Args: TArray<string>;
  const Initial: T;
  HasInitial: Boolean;
  out Value: T;
  out Res: TCommandLineResult
): Boolean;
begin
  Value := System.Default(T);
  Res := System.Default(TCommandLineResult);
  var Def := TCommandLineDef.Create(TypeInfo(T));
  var P := Def.Parse(Args);
  if P.Help then
  begin
    var R := TCommandLineReader.Create(Def, Def.Empty(P.HelpSub));
    var W := TCommandLineDefaults.Create;
    Defaults<T>(R, W, Initial, HasInitial);
    Def.Observe(R);
    Res.Outcome := TCommandLineOutcome.coHelp;
    Res.Text := Def.HelpText(P.HelpSub, W);
    Exit(False);
  end;
  if P.Version then
  begin
    Res.Outcome := TCommandLineOutcome.coVersion;
    Res.Text := Def.ProgramName + ' ' + Def.Version + #10;
    Exit(False);
  end;
  var R := TCommandLineReader.Create(Def, P);
  if HasInitial then
    Value := Initial;
  try
    SerialRead<T>(R, Value, CommandLineShapes);
  except
    on ESerializationError do
    begin
      // The errors are those the reader recorded
    end;
  end;
  Def.Observe(R);
  Res.Errors := Def.Errors(P, R);
  if Length(Res.Errors) = 0 then
    Exit(True);
  if not (HasInitial and SameInstance(Value, Initial)) and not IsRefCountedObject(Value) then
    FreeIfClass(Value);
  Value := System.Default(T);
  Res.Outcome := TCommandLineOutcome.coError;
  Res.ExitCode := 2;
  Res.Text := Def.ErrorText(P.Sub, Res.Errors);
  Result := False;
end;

class procedure TCommandLine.Finish(const Res: TCommandLineResult);
begin
  if Res.Outcome = TCommandLineOutcome.coError then
    Write(ErrOutput, Res.Text)
  else
    Write(Res.Text);
  Halt(Res.ExitCode);
end;

class function TCommandLine.Parse<T>: T;
begin
  Result := Parse<T>(Arguments);
end;

class function TCommandLine.Parse<T>(const Args: TArray<string>): T;
begin
  var Res: TCommandLineResult;
  if not Run<T>(Args, System.Default(T), False, Result, Res) then
    Finish(Res);
end;

class function TCommandLine.Parse<T>(const Args: TArray<string>; const Initial: T): T;
begin
  var Res: TCommandLineResult;
  if not Run<T>(Args, Initial, True, Result, Res) then
    Finish(Res);
end;

class function TCommandLine.TryParse<T>(
  const Args: TArray<string>;
  out Value: T;
  out Res: TCommandLineResult
): Boolean;
begin
  Result := Run<T>(Args, System.Default(T), False, Value, Res);
end;

class function TCommandLine.TryParse<T>(
  const Args: TArray<string>;
  const Initial: T;
  out Value: T;
  out Res: TCommandLineResult
): Boolean;
begin
  Result := Run<T>(Args, Initial, True, Value, Res);
end;

class function TCommandLine.Help<T>: string;
begin
  var Def := TCommandLineDef.Create(TypeInfo(T));
  var R := TCommandLineReader.Create(Def, Def.Empty(-1));
  var W := TCommandLineDefaults.Create;
  Defaults<T>(R, W, System.Default(T), False);
  Def.Observe(R);
  Result := Def.HelpText(-1, W);
end;

// The type Value was read as: the class of an instance, which may be a subcommand of T
class function TCommandLine.RuntimeType<T>(const Value: T): TRttiType;
begin
  var Ctx := TRttiContext.Create;
  Result := Ctx.GetType(TypeInfo(T));
  if not Result.IsInstance then
    Exit;
  var Instance := TValue.From<T>(Value).AsObject;
  if Instance = nil then
    raise EArgumentNilException.Create('the value of the arguments is nil');
  Result := Ctx.GetType(Instance.ClassType);
end;

class function TCommandLine.Error<T>(
  const Value: T;
  const Message: string
): TCommandLineResult;
begin
  Result := CommandLineOwnError(RuntimeType<T>(Value), False, '', Message);
end;

class function TCommandLine.Error<T>(
  const Value: T;
  const Member, Message: string
): TCommandLineResult;
begin
  Result := CommandLineOwnError(RuntimeType<T>(Value), True, Member, Message);
end;

class procedure TCommandLine.Fail<T>(const Value: T; const Message: string);
begin
  Finish(Error<T>(Value, Message));
end;

class procedure TCommandLine.Fail<T>(const Value: T; const Member, Message: string);
begin
  Finish(Error<T>(Value, Member, Message));
end;
