const
  // What JSON can hold (docs/spec/stdlib/Puy.Serialization/README.md 7.3)
  JsonShapes = [
    TSerialShape.ssNested,
    TSerialShape.ssArray,
    TSerialShape.ssMap,
    TSerialShape.ssNull,
    TSerialShape.ssJsonValue
  ];

class function TJson.OpenWriter(
  const Writer: TJsonTextWriter;
  const Options: TSerialOptions
): TJsonSerialWriter;
begin
  if Options.Indent > 0 then
  begin
    Writer.Formatting := TJsonFormatting.Indented;
    Writer.Indentation := Min(Options.Indent, 32);
  end;
  Writer.MaxDepth := Options.MaxDepth;
  Result := TJsonSerialWriter.Create(Writer, Options);
end;

class function TJson.ParseOptions(
  const Options: TSerialOptions;
  MaxBytes: Int64
): TJSONParseOptions;
begin
  Result := TJSONParseOptions.Default;
  if Options.DuplicateKeys = TSerialDuplicateKeys.sdLastWins then
    Result.DuplicateKeys := TJSONDuplicateKeys.dkLastWins;
  Result.MaxDepth := Options.MaxDepth;
  if MaxBytes > 0 then
    Result.MaxBytes := MaxBytes;
end;

// Reads the value and checks the end of the input; an instance made before an error is freed
// (a manually managed one) or released (a reference counted one) before the error is raised.
class function TJson.ReadValue<T>(const R: TJsonSerialReader): T;
begin
  Result := System.Default(T);
  try
    SerialRead<T>(R, Result, JsonShapes);
    R.Finish;
  except
    if not IsRefCountedObject(Result) then
      FreeIfClass(Result);
    Result := System.Default(T);
    raise;
  end;
end;

class function TJson.Serialize<T>(const Value: T): string;
begin
  Result := Serialize<T>(Value, TSerialOptions.Default);
end;

class function TJson.Serialize<T>(const Value: T; const Options: TSerialOptions): string;
begin
  var Writer := TJsonTextWriter.Create;
  SerialWrite<T>(OpenWriter(Writer, Options), Value, JsonShapes);
  Result := Writer.ToString;
end;

class procedure TJson.SerializeStream<T>(const Value: T; const Stream: TStream);
begin
  SerializeStream<T>(Value, Stream, TSerialOptions.Default);
end;

class procedure TJson.SerializeStream<T>(
  const Value: T;
  const Stream: TStream;
  const Options: TSerialOptions
);
begin
  var Writer := TJsonTextWriter.Create(Stream);
  SerialWrite<T>(OpenWriter(Writer, Options), Value, JsonShapes);
  Writer.Flush;
end;

class function TJson.Deserialize<T>(const S: string): T;
begin
  Result := Deserialize<T>(S, TSerialOptions.Default);
end;

class function TJson.Deserialize<T>(const S: string; const Options: TSerialOptions): T;
begin
  var Reader := TJsonTextReader.Create(S, ParseOptions(Options, 0));
  Result := ReadValue<T>(TJsonSerialReader.Create(Reader, Options));
end;

class function TJson.DeserializeStream<T>(const Stream: TStream): T;
begin
  Result := DeserializeStream<T>(Stream, TSerialOptions.Default, 0);
end;

class function TJson.DeserializeStream<T>(
  const Stream: TStream;
  const Options: TSerialOptions;
  MaxBytes: Int64
): T;
begin
  var Reader := TJsonTextReader.Create(Stream, ParseOptions(Options, MaxBytes));
  Result := ReadValue<T>(TJsonSerialReader.Create(Reader, Options));
end;

class function TJson.SerializeObject(const Obj: TObject): string;
begin
  Result := SerializeObject(Obj, TSerialOptions.Default);
end;

class function TJson.SerializeObject(const Obj: TObject; const Options: TSerialOptions): string;
begin
  var Writer := TJsonTextWriter.Create;
  TSerialRtti.Write(OpenWriter(Writer, Options), TValue.From<TObject>(Obj));
  Result := Writer.ToString;
end;

class function TJson.DeserializeObject(const S: string; AClass: TClass): TObject;
begin
  Result := DeserializeObject(S, AClass, TSerialOptions.Default);
end;

class function TJson.DeserializeObject(
  const S: string;
  AClass: TClass;
  const Options: TSerialOptions
): TObject;
begin
  if AClass = nil then
    raise EArgumentException.Create('the class of TJson.DeserializeObject is nil');
  var Context := TRttiContext.Create;
  var Reader := TJsonTextReader.Create(S, ParseOptions(Options, 0));
  var R := TJsonSerialReader.Create(Reader, Options);
  var V := TSerialRtti.Read(R, Context.GetType(AClass));
  try
    R.Finish;
  except
    var O := V.AsObject;
    if (O <> nil) and not IsRefCountedObject(O) then
      O.Free;
    raise;
  end;
  Result := V.AsObject;
end;

class function TJson.ToJSONValue<T>(const Value: T): TJSONValue;
begin
  Result := ToJSONValue<T>(Value, TSerialOptions.Default);
end;

class function TJson.ToJSONValue<T>(const Value: T; const Options: TSerialOptions): TJSONValue;
begin
  var W := TJSONValueSerialWriter.Create(Options);
  SerialWrite<T>(W, Value, JsonShapes);
  Result := W.Value;
end;

class function TJson.FromJSONValue<T>(const Value: TJSONValue): T;
begin
  Result := FromJSONValue<T>(Value, TSerialOptions.Default);
end;

class function TJson.FromJSONValue<T>(const Value: TJSONValue; const Options: TSerialOptions): T;
begin
  Result := ReadValue<T>(TJSONValueSerialReader.Create(Value, Options));
end;
