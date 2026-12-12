const
  // The largest integer a double holds exactly with its neighbours (2^53 - 1): larger ones are
  // written as strings with LargeIntegersAsString
  JsonSafeInteger = 9007199254740991;

constructor TJsonSerialWriter.Create(const Writer: TJsonTextWriter; const Options: TSerialOptions);
begin
  inherited Create(Options);
  if Writer = nil then
    raise EArgumentException.Create('the writer of a TJsonSerialWriter is nil');
  FWriter := Writer;
end;

// A call the JSON writer refused (outside the order of TSerialWriter's calls).
function TJsonSerialWriter.CallError(const E: EJSONException): ESerializationError;
begin
  Result := ESerializationError.Create(
    [
      TSerialError.Create(
        Path,
        TSerialErrorKind.sekInvalidValue,
        'invalid writer call: ' + E.Message
      )
    ]
  );
end;

procedure TJsonSerialWriter.BeginObject(const TypeName: string);
begin
  CheckDepth;
  try
    FWriter.WriteStartObject;
  except
    on E: EJSONException do
      Exception.RaiseOuterException(CallError(E));
  end;
  Opened(True);
end;

procedure TJsonSerialWriter.WriteName(const Name: string);
begin
  try
    FWriter.WritePropertyName(Name);
  except
    on E: EJSONException do
      Exception.RaiseOuterException(CallError(E));
  end;
  Named(Name);
end;

procedure TJsonSerialWriter.EndObject;
begin
  try
    FWriter.WriteEndObject;
  except
    on E: EJSONException do
      Exception.RaiseOuterException(CallError(E));
  end;
  Closed;
end;

procedure TJsonSerialWriter.BeginArray(Count: Int64);
begin
  CheckDepth;
  try
    FWriter.WriteStartArray;
  except
    on E: EJSONException do
      Exception.RaiseOuterException(CallError(E));
  end;
  Opened(False);
end;

procedure TJsonSerialWriter.EndArray;
begin
  try
    FWriter.WriteEndArray;
  except
    on E: EJSONException do
      Exception.RaiseOuterException(CallError(E));
  end;
  Closed;
end;

procedure TJsonSerialWriter.WriteNull;
begin
  try
    FWriter.WriteNull;
  except
    on E: EJSONException do
      Exception.RaiseOuterException(CallError(E));
  end;
  Written;
end;

procedure TJsonSerialWriter.WriteBoolean(V: Boolean);
begin
  try
    FWriter.WriteValue(V);
  except
    on E: EJSONException do
      Exception.RaiseOuterException(CallError(E));
  end;
  Written;
end;

procedure TJsonSerialWriter.WriteText(const V: string);
begin
  try
    FWriter.WriteValue(V);
  except
    on E: EJSONException do
      Exception.RaiseOuterException(CallError(E));
  end;
  Written;
end;

procedure TJsonSerialWriter.WriteInt64(V: Int64);
begin
  if Options.LargeIntegersAsString and ((V > JsonSafeInteger) or (V < -JsonSafeInteger)) then
  begin
    WriteText(IntToStr(V));
    Exit;
  end;
  try
    FWriter.WriteValue(V);
  except
    on E: EJSONException do
      Exception.RaiseOuterException(CallError(E));
  end;
  Written;
end;

procedure TJsonSerialWriter.WriteUInt64(V: UInt64);
begin
  if Options.LargeIntegersAsString and (V > JsonSafeInteger) then
  begin
    WriteText(IntToStr(V));
    Exit;
  end;
  try
    FWriter.WriteValue(V);
  except
    on E: EJSONException do
      Exception.RaiseOuterException(CallError(E));
  end;
  Written;
end;

// A Double or Single: NaN and the infinities as strings with FloatSpecials, an error without.
procedure TJsonSerialWriter.WriteReal(V: Double; IsSingle: Boolean);
begin
  if IsNan(V) or IsInfinite(V) then
  begin
    var Name := 'NaN';
    if IsInfinite(V) and (V > 0) then
      Name := 'Infinity'
    else if IsInfinite(V) then
      Name := '-Infinity';
    if not Options.FloatSpecials then
      Fail(TSerialErrorKind.sekInvalidValue, Name + ' cannot be written as a JSON number');
    WriteText(Name);
    Exit;
  end;
  try
    if IsSingle then
      FWriter.WriteValue(Single(V))
    else
      FWriter.WriteValue(V);
  except
    on E: EJSONException do
      Exception.RaiseOuterException(CallError(E));
  end;
  Written;
end;

procedure TJsonSerialWriter.WriteDouble(V: Double);
begin
  WriteReal(V, False);
end;

procedure TJsonSerialWriter.WriteSingle(V: Single);
begin
  WriteReal(V, True);
end;

procedure TJsonSerialWriter.WriteCurrency(V: Currency);
begin
  try
    FWriter.WriteValue(V);
  except
    on E: EJSONException do
      Exception.RaiseOuterException(CallError(E));
  end;
  Written;
end;

procedure TJsonSerialWriter.WriteString(const V: string);
begin
  WriteText(V);
end;

procedure TJsonSerialWriter.WriteBytes(const V: TBytes);
begin
  WriteText(TNetEncoding.Base64.EncodeBytesToString(V));
end;

procedure TJsonSerialWriter.WriteDateTime(V: TDateTime);
begin
  WriteText(DateTimeText(V));
end;

procedure TJsonSerialWriter.WriteInstant(V: TInstant);
begin
  WriteText(V.ToString);
end;

procedure TJsonSerialWriter.WriteEnum(const Name: string; Ordinal: Int64);
begin
  WriteText(Name);
end;

procedure TJsonSerialWriter.WriteNumber(const Text: string);
begin
  try
    FWriter.WriteNumber(Text);
  except
    on E: EJSONException do
      Exception.RaiseOuterException(CallError(E));
  end;
  Written;
end;

function TJsonSerialWriter.Format: TSerialFormat;
begin
  Result := TSerialFormat.sfJson;
end;
