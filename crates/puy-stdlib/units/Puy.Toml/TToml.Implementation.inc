{ TToml }

// The value of one node of the parser (a table or an array still empty).
function TomlNodeValue(const N: TTomlNode): TTomlValue;
begin
  case N.Kind of
    0: Result := TTomlString.Create(N.Text);
    1: Result := TTomlInteger.Create(N.Int);
    2: Result := TTomlFloat.Create(N.Float);
    3: Result := TTomlBoolean.Create(N.Int <> 0);
    4: Result := TTomlDateTime.Create(
      TTomlDateTimeKind(N.DateKind),
      N.Year,
      N.Month,
      N.Day,
      N.Hour,
      N.Minute,
      N.Second,
      N.Nanosecond,
      N.Offset
    );
    5: Result := TTomlArray.Create;
  else
    begin
      var T := TTomlTable.Create;
      T.IsInline := N.Marked;
      Result := T;
    end;
  end;
end;

class function TToml.Parse(const S: string): TTomlTable;
begin
  var Parsed := Puy.Toml.Native.Parse(S);
  if not Parsed.Ok then
    raise ETomlParseError.Create(Parsed.Message, Parsed.Line, Parsed.Column);
  // The nodes come in pre-order: each table or array is followed by its Count children
  Result := TTomlTable(TomlNodeValue(Parsed.Nodes[0]));
  var Stack: TArray<TTomlValue>;
  var Left: TArray<Integer>;
  SetLength(Stack, 16);
  SetLength(Left, 16);
  Stack[0] := Result;
  Left[0] := Parsed.Nodes[0].Count;
  var Depth := 1;
  for var I := 1 to High(Parsed.Nodes) do
  begin
    while Left[Depth - 1] = 0 do
      Dec(Depth);
    var N := Parsed.Nodes[I];
    var V := TomlNodeValue(N);
    var Top := Stack[Depth - 1];
    if Top.Kind = TTomlKind.tkTable then
      TTomlTable(Top).Values[N.Key] := V
    else
      TTomlArray(Top).Add(V);
    Dec(Left[Depth - 1]);
    if (N.Kind >= 5) and (N.Count > 0) then
    begin
      if Depth = Length(Stack) then
      begin
        SetLength(Stack, Depth * 2);
        SetLength(Left, Depth * 2);
      end;
      Stack[Depth] := V;
      Left[Depth] := N.Count;
      Inc(Depth);
    end;
  end;
end;

class function TToml.Load(const Path: string): TTomlTable;
begin
  Result := Parse(TFile.ReadAllText(Path));
end;

// Parses S for a typed reading: an error of the input is the ESerializationError of one
// sekSyntax (sekDepth for the depth) at the top level.
class function TToml.ParseForReading(const S: string): TTomlTable;
begin
  Result := nil;
  try
    Result := Parse(S);
  except
    on E: ETomlParseError do
    begin
      var Kind := TSerialErrorKind.sekSyntax;
      if Pos('maximum nesting depth of ', E.Message) = 1 then
        Kind := TSerialErrorKind.sekDepth;
      Exception.RaiseOuterException(
        ESerializationError.Create(
          [
            TSerialError.Create(
              '',
              Kind,
              E.Message
            )
          ]
        )
      );
    end;
  end;
end;

// Reads the value; an instance made before an error is freed (a manually managed one) or
// released (a reference counted one) before the error is raised.
class function TToml.ReadValue<T>(const R: TTomlSerialReader): T;
begin
  Result := System.Default(T);
  try
    SerialRead<T>(R, Result, TomlShapes);
    R.Finish;
  except
    if not IsRefCountedObject(Result) then
      FreeIfClass(Result);
    Result := System.Default(T);
    raise;
  end;
end;

class function TToml.Serialize<T>(const Value: T): string;
begin
  Result := Serialize<T>(Value, TSerialOptions.Default);
end;

class function TToml.Serialize<T>(const Value: T; const Options: TSerialOptions): string;
begin
  Result := ToTable<T>(Value, Options).ToToml;
end;

class function TToml.Deserialize<T>(const S: string): T;
begin
  Result := Deserialize<T>(S, TSerialOptions.Default);
end;

class function TToml.Deserialize<T>(const S: string; const Options: TSerialOptions): T;
begin
  Result := ReadValue<T>(TTomlSerialReader.Create(ParseForReading(S), Options));
end;

class function TToml.ToTable<T>(const Value: T): TTomlTable;
begin
  Result := ToTable<T>(Value, TSerialOptions.Default);
end;

class function TToml.ToTable<T>(const Value: T; const Options: TSerialOptions): TTomlTable;
begin
  var W := TTomlSerialWriter.Create(Options);
  SerialWrite<T>(W, Value, TomlShapes);
  Result := W.Table;
end;

class function TToml.FromTable<T>(const Table: TTomlTable): T;
begin
  Result := FromTable<T>(Table, TSerialOptions.Default);
end;

class function TToml.FromTable<T>(const Table: TTomlTable; const Options: TSerialOptions): T;
begin
  Result := ReadValue<T>(TTomlSerialReader.Create(Table, Options));
end;
