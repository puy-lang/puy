// A string of a recorded line: \ as \\, LF as \n and the other characters U+0000 to U+001F as
// \u00xx.
function SerialRecordedText(const S: string): string;
begin
  Result := '';
  var Start := 1;
  for var I := 1 to Length(S) do
    if (S[I] = '\') or (Ord(S[I]) < $20) then
    begin
      Result := Result + Copy(S, Start, I - Start);
      if S[I] = '\' then
        Result := Result + '\\'
      else if S[I] = #10 then
        Result := Result + '\n'
      else
        Result := Result + '\u' + LowerCase(IntToHex(Ord(S[I]), 4));
      Start := I + 1;
    end;
  Result := Result + Copy(S, Start, Length(S) - Start + 1);
end;

constructor TSerialRecorder.Create;
begin
  inherited Create(TSerialOptions.Default);
  FFormat := TSerialFormat.sfJson;
end;

constructor TSerialRecorder.Create(const Options: TSerialOptions; AFormat: TSerialFormat);
begin
  inherited Create(Options);
  FFormat := AFormat;
end;

procedure TSerialRecorder.Add(const Method, Argument: string);
begin
  var Line := Method;
  if Argument <> '' then
    Line := Line + ' ' + Argument;
  if FCount = Length(FLines) then
    SetLength(FLines, FCount * 2 + 16);
  FLines[FCount] := Line;
  Inc(FCount);
end;

procedure TSerialRecorder.BeginObject(const TypeName: string);
begin
  CheckDepth;
  Add('BeginObject', SerialRecordedText(TypeName));
  Opened(True);
end;

procedure TSerialRecorder.WriteName(const Name: string);
begin
  Add('WriteName', SerialRecordedText(Name));
  Named(Name);
end;

procedure TSerialRecorder.EndObject;
begin
  Add('EndObject', '');
  Closed;
end;

procedure TSerialRecorder.BeginArray(Count: Int64);
begin
  CheckDepth;
  Add('BeginArray', IntToStr(Count));
  Opened(False);
end;

procedure TSerialRecorder.EndArray;
begin
  Add('EndArray', '');
  Closed;
end;

procedure TSerialRecorder.WriteNull;
begin
  Add('WriteNull', '');
  Written;
end;

procedure TSerialRecorder.WriteBoolean(V: Boolean);
begin
  if V then
    Add('WriteBoolean', 'True')
  else
    Add('WriteBoolean', 'False');
  Written;
end;

procedure TSerialRecorder.WriteInt64(V: Int64);
begin
  Add('WriteInt64', IntToStr(V));
  Written;
end;

procedure TSerialRecorder.WriteUInt64(V: UInt64);
begin
  Add('WriteUInt64', IntToStr(V));
  Written;
end;

procedure TSerialRecorder.WriteDouble(V: Double);
begin
  Add('WriteDouble', FloatToStr(V));
  Written;
end;

procedure TSerialRecorder.WriteSingle(V: Single);
begin
  Add('WriteSingle', FloatToStr(V));
  Written;
end;

procedure TSerialRecorder.WriteCurrency(V: Currency);
begin
  Add('WriteCurrency', TValue.From<Currency>(V).ToString);
  Written;
end;

procedure TSerialRecorder.WriteString(const V: string);
begin
  Add('WriteString', SerialRecordedText(V));
  Written;
end;

procedure TSerialRecorder.WriteBytes(const V: TBytes);
begin
  var Hex := '';
  for var B in V do
    Hex := Hex + LowerCase(IntToHex(B, 2));
  Add('WriteBytes', Hex);
  Written;
end;

procedure TSerialRecorder.WriteDateTime(V: TDateTime);
begin
  Add('WriteDateTime', DateTimeText(V));
  Written;
end;

procedure TSerialRecorder.WriteInstant(V: TInstant);
begin
  Add('WriteInstant', V.ToString);
  Written;
end;

procedure TSerialRecorder.WriteEnum(const Name: string; Ordinal: Int64);
begin
  Add('WriteEnum', SerialRecordedText(Name) + ' ' + IntToStr(Ordinal));
  Written;
end;

procedure TSerialRecorder.WriteNumber(const Text: string);
begin
  Add('WriteNumber', SerialRecordedText(Text));
  Written;
end;

function TSerialRecorder.Format: TSerialFormat;
begin
  Result := FFormat;
end;

function TSerialRecorder.ToString: string;
begin
  Result := '';
  for var I := 0 to FCount - 1 do
    Result := Result + FLines[I] + #10;
end;
