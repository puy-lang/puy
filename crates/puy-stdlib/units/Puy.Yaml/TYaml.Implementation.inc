{ TYaml }

// The value of one node of the parser (a sequence or a mapping still empty).
function YamlNodeValue(const N: TYamlNode; const Texts: TArray<string>): TYamlValue;
begin
  case N.Kind of
    0: Result := TYamlNull.Create;
    1: Result := TYamlString.Create(Texts[N.Count]);
    2: Result := TYamlInteger.Create(N.Int);
    3: Result := TYamlFloat.Create(N.Float);
    4: Result := TYamlBoolean.Create(N.Int <> 0);
    5:
    begin
      var S := TYamlSequence.Create;
      S.IsFlow := N.Flow;
      Result := S;
    end;
  else
    begin
      var M := TYamlMapping.Create;
      M.IsFlow := N.Flow;
      Result := M;
    end;
  end;
end;

// The documents of S as one sequence.
function YamlDocuments(const S: string; Version: TYamlVersion; Single: Boolean): TYamlSequence;
begin
  var Parsed := Puy.Yaml.Native.Parse(S, Version = TYamlVersion.yv11, Single);
  if not Parsed.Ok then
    raise EYamlParseError.Create(Parsed.Message, Parsed.Line, Parsed.Column);
  // The nodes come in pre-order: each sequence or mapping is followed by its Count children
  Result := TYamlSequence(YamlNodeValue(Parsed.Nodes[0], Parsed.Texts));
  var Stack: TArray<TYamlValue>;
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
    var V := YamlNodeValue(N, Parsed.Texts);
    var Top := Stack[Depth - 1];
    if Top.Kind = TYamlKind.ykMapping then
      TYamlMapping(Top).Values[Parsed.Texts[N.Key]] := V
    else
      TYamlSequence(Top).Add(V);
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

class function TYaml.Parse(const S: string; Version: TYamlVersion): TYamlValue;
begin
  Result := YamlDocuments(S, Version, True)[0];
end;

class function TYaml.ParseAll(const S: string; Version: TYamlVersion): TArray<TYamlValue>;
begin
  var Documents := YamlDocuments(S, Version, False);
  SetLength(Result, Documents.Count);
  for var I := 0 to Documents.Count - 1 do
    Result[I] := Documents[I];
end;

class function TYaml.Load(const Path: string; Version: TYamlVersion): TYamlValue;
begin
  Result := Parse(TFile.ReadAllText(Path), Version);
end;

class function TYaml.LoadAll(const Path: string; Version: TYamlVersion): TArray<TYamlValue>;
begin
  Result := ParseAll(TFile.ReadAllText(Path), Version);
end;

class function TYaml.WriteAll(const Documents: TArray<TYamlValue>): string;
begin
  var Text := Default(TYamlText);
  for var Document in Documents do
  begin
    if Document = nil then
      raise EArgumentException.Create('a YAML document cannot be nil');
    Text.Add('---'#10);
    YamlBlock(Document, '', '  ', Text);
  end;
  Result := Text.ToString;
end;

// The documents of S for a typed reading: an error of the input is the ESerializationError of one
// sekSyntax (sekDepth for the depth) at the top level.
class function TYaml.ParseForReading(
  const S: string;
  Version: TYamlVersion;
  Single: Boolean
): TYamlSequence;
begin
  Result := nil;
  try
    Result := YamlDocuments(S, Version, Single);
  except
    on E: EYamlParseError do
    begin
      var Kind := TSerialErrorKind.sekSyntax;
      if TSerialRules.IsDepthMessage(E.Message) then
        Kind := TSerialErrorKind.sekDepth;
      Exception.RaiseOuterException(
        ESerializationError.Create([
          TSerialError.Create(
            '',
            Kind,
            E.Message
          )
        ])
      );
    end;
  end;
end;

// Reads the value; an instance made before an error is freed (a manually managed one) or
// released (a reference counted one) before the error is raised.
class function TYaml.ReadValue<T>(const R: TYamlSerialReader): T;
begin
  Result := System.Default(T);
  try
    SerialRead<T>(R, Result, YamlShapes);
    R.Finish;
  except
    if not IsRefCountedObject(Result) then
      FreeIfClass(Result);
    Result := System.Default(T);
    raise;
  end;
end;

class function TYaml.Serialize<T>(const Value: T): string;
begin
  Result := Serialize<T>(Value, TSerialOptions.Default);
end;

class function TYaml.Serialize<T>(const Value: T; const Options: TSerialOptions): string;
begin
  Result := ToYamlValue<T>(Value, Options).ToYaml;
end;

class function TYaml.SerializeAll<T>(const Values: TArray<T>): string;
begin
  Result := SerializeAll<T>(Values, TSerialOptions.Default);
end;

// The documents are written as the elements of one array, so that the path of an error starts
// with the index of its document.
class function TYaml.SerializeAll<T>(
  const Values: TArray<T>;
  const Options: TSerialOptions
): string;
begin
  var W := TYamlSerialWriter.Create(Options);
  W.BeginArray(Length(Values));
  for var Value in Values do
    SerialWrite<T>(W, Value, YamlShapes);
  W.EndArray;
  var Documents: TArray<TYamlValue>;
  SetLength(Documents, Length(Values));
  var Written := W.Value.AsSequence;
  for var I := 0 to High(Documents) do
    Documents[I] := Written[I];
  Result := WriteAll(Documents);
end;

class function TYaml.Deserialize<T>(const S: string; Version: TYamlVersion): T;
begin
  Result := Deserialize<T>(S, TSerialOptions.Default, Version);
end;

class function TYaml.Deserialize<T>(
  const S: string;
  const Options: TSerialOptions;
  Version: TYamlVersion
): T;
begin
  Result := FromYamlValue<T>(ParseForReading(S, Version, True)[0], Options);
end;

class function TYaml.DeserializeAll<T>(const S: string; Version: TYamlVersion): TArray<T>;
begin
  Result := DeserializeAll<T>(S, TSerialOptions.Default, Version);
end;

// The documents are read as the elements of one array (SerializeAll). The instances made before
// an error are freed or released, as in ReadValue.
class function TYaml.DeserializeAll<T>(
  const S: string;
  const Options: TSerialOptions;
  Version: TYamlVersion
): TArray<T>;
begin
  var Documents := ParseForReading(S, Version, False);
  var R := TYamlSerialReader.Create(Documents, Options);
  SetLength(Result, Documents.Count);
  try
    R.BeginArray;
    var I := 0;
    while R.NextElement do
    begin
      SerialRead<T>(R, Result[I], YamlShapes);
      Inc(I);
    end;
    R.Finish;
  except
    for var Value in Result do
      if not IsRefCountedObject(Value) then
        FreeIfClass(Value);
    Result := nil;
    raise;
  end;
end;

class function TYaml.ToYamlValue<T>(const Value: T): TYamlValue;
begin
  Result := ToYamlValue<T>(Value, TSerialOptions.Default);
end;

class function TYaml.ToYamlValue<T>(const Value: T; const Options: TSerialOptions): TYamlValue;
begin
  var W := TYamlSerialWriter.Create(Options);
  SerialWrite<T>(W, Value, YamlShapes);
  Result := W.Value;
end;

class function TYaml.FromYamlValue<T>(const Value: TYamlValue): T;
begin
  Result := FromYamlValue<T>(Value, TSerialOptions.Default);
end;

class function TYaml.FromYamlValue<T>(const Value: TYamlValue; const Options: TSerialOptions): T;
begin
  Result := ReadValue<T>(TYamlSerialReader.Create(Value, Options));
end;
