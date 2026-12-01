constructor TJsonTextWriter.Create;
begin
  inherited Create;
  Init;
end;

constructor TJsonTextWriter.Create(const TextWriter: TTextWriter);
begin
  inherited Create;
  if TextWriter = nil then
    raise EArgumentException.Create('the text writer of a TJsonTextWriter is nil');
  FTextWriter := TextWriter;
  Init;
end;

constructor TJsonTextWriter.Create(const Stream: TStream);
begin
  inherited Create;
  if Stream = nil then
    raise EArgumentException.Create('the stream of a TJsonTextWriter is nil');
  FStream := Stream;
  Init;
end;

procedure TJsonTextWriter.Init;
begin
  FIndentation := 4;
  FMaxDepth := JsonDepthLimit(0);
end;

destructor TJsonTextWriter.Destroy;
begin
  Flush;
  inherited Destroy;
end;

procedure TJsonTextWriter.Drain;
begin
  if FBuffer = '' then
    Exit;
  if FTextWriter <> nil then
  begin
    var Text := FBuffer;
    FBuffer := '';
    FTextWriter.Write(Text);
  end
  else if FStream <> nil then
  begin
    var Bytes := TEncoding.Default.GetBytes(FBuffer);
    while FBytesWritten < Length(Bytes) do
    begin
      var Written := FStream.Write(Bytes, FBytesWritten, Length(Bytes) - FBytesWritten);
      if Written <= 0 then
        raise EWriteError.Create('could not write JSON text to the stream');
      Inc(FBytesWritten, Written);
    end;
    FBuffer := '';
    FBytesWritten := 0;
  end;
end;

procedure TJsonTextWriter.Flush;
begin
  Drain;
  if FTextWriter <> nil then
    FTextWriter.Flush;
end;

function TJsonTextWriter.ToString: string;
begin
  if (FTextWriter = nil) and (FStream = nil) then
    Exit(FBuffer);
  Result := inherited ToString;
end;

procedure TJsonTextWriter.Append(const Text: string);
begin
  AppendRange(Text, 1, Length(Text));
end;

procedure TJsonTextWriter.AppendRange(const Text: string; Index, Count: Integer);
begin
  if Count = 0 then
    Exit;
  if (FTextWriter = nil) and (FStream = nil) then
  begin
    FBuffer := FBuffer + Copy(Text, Index, Count);
    Exit;
  end;
  while Count > 0 do
  begin
    var Take := 4096 - Length(FBuffer);
    if Take > Count then
      Take := Count;
    // Keep a surrogate pair in the same write, even when it straddles the buffer limit.
    if (Take > 0) and (Take < Count) and (Ord(Text[Index + Take]) >= $DC00) and
      (Ord(Text[Index + Take]) <= $DFFF) then
      Dec(Take);
    FBuffer := FBuffer + Copy(Text, Index, Take);
    Inc(Index, Take);
    Dec(Count, Take);
    if (Count > 0) or (Length(FBuffer) = 4096) then
      Drain;
  end;
end;

procedure TJsonTextWriter.AppendQuoted(const Text: string);
begin
  Append('"');
  var First := 1;
  var Index := 1;
  while Index <= Length(Text) do
  begin
    var At := Index;
    var Escaped := JsonEscapeAt(Text, Index, FEscapeNonAscii);
    if Escaped <> '' then
    begin
      AppendRange(Text, First, At - First);
      Append(Escaped);
      First := Index;
    end;
  end;
  AppendRange(Text, First, Index - First);
  Append('"');
end;

procedure TJsonTextWriter.NewLine(Depth: Integer);
begin
  if FFormatting <> TJsonFormatting.Indented then
    Exit;
  Append(#10);
  var Width := FIndentation;
  if Width > 32 then
    Width := 32;
  if Width > 0 then
    Append(StringOfChar(' ', Int64(Depth) * Width));
end;

procedure TJsonTextWriter.BeforeItem(HasItems: Boolean);
begin
  if HasItems then
    Append(',');
  NewLine(FDepth);
end;

procedure TJsonTextWriter.BeforeValue;
begin
  if FDepth = 0 then
  begin
    if FRootWritten then
      raise EJSONException.Create('the top-level value is already written');
    FRootWritten := True;
    Exit;
  end;
  var Frame := FFrames[FDepth - 1];
  if Frame.IsObject then
  begin
    if not Frame.HasName then
      raise EJSONException.Create('a property name is expected');
    Frame.HasName := False;
  end
  else
    BeforeItem(Frame.HasItems);
  Frame.HasItems := True;
  FFrames[FDepth - 1] := Frame;
end;

procedure TJsonTextWriter.WritePropertyName(const Name: string);
begin
  if (FDepth = 0) or not FFrames[FDepth - 1].IsObject or FFrames[FDepth - 1].HasName then
    raise EJSONException.Create('a property name is not allowed here');
  BeforeItem(FFrames[FDepth - 1].HasItems);
  AppendQuoted(Name);
  if FFormatting = TJsonFormatting.Indented then
    Append(': ')
  else
    Append(':');
  FFrames[FDepth - 1].HasName := True;
end;

procedure TJsonTextWriter.StartContainer(IsObject: Boolean; const Opening: string);
begin
  var Limit := JsonDepthLimit(FMaxDepth);
  if FDepth >= Limit then
    raise EJSONException.Create(JsonDepthError(Limit));
  BeforeValue;
  if FDepth = Length(FFrames) then
    SetLength(FFrames, FDepth + 1);
  FFrames[FDepth] := Default(TFrame);
  FFrames[FDepth].IsObject := IsObject;
  Inc(FDepth);
  Append(Opening);
end;

procedure TJsonTextWriter.EndContainer(IsObject: Boolean; const Closing, MethodName: string);
begin
  if FDepth = 0 then
    raise EJSONException.Create(MethodName + ' does not match: nothing is open');
  var Frame := FFrames[FDepth - 1];
  if (Frame.IsObject <> IsObject) or Frame.HasName then
  begin
    var Kind := 'array';
    if Frame.IsObject then
      Kind := 'object';
    raise EJSONException.Create(MethodName + ' does not match the open ' + Kind);
  end;
  Dec(FDepth);
  if Frame.HasItems then
    NewLine(FDepth);
  Append(Closing);
  if FDepth = 0 then
    Flush;
end;

procedure TJsonTextWriter.WriteStartObject;
begin
  StartContainer(True, '{');
end;

procedure TJsonTextWriter.WriteEndObject;
begin
  EndContainer(True, '}', 'WriteEndObject');
end;

procedure TJsonTextWriter.WriteStartArray;
begin
  StartContainer(False, '[');
end;

procedure TJsonTextWriter.WriteEndArray;
begin
  EndContainer(False, ']', 'WriteEndArray');
end;

procedure TJsonTextWriter.WriteScalar(const Text: string);
begin
  BeforeValue;
  Append(Text);
  if FDepth = 0 then
    Flush;
end;

procedure TJsonTextWriter.WriteValue(const Value: string);
begin
  BeforeValue;
  AppendQuoted(Value);
  if FDepth = 0 then
    Flush;
end;

procedure TJsonTextWriter.WriteValue(Value: Int64);
begin
  WriteScalar(IntToStr(Value));
end;

procedure TJsonTextWriter.WriteValue(Value: UInt64);
begin
  WriteScalar(IntToStr(Value));
end;

procedure TJsonTextWriter.WriteReal(const Text: string);
begin
  if Text = 'NAN' then
    raise EJSONException.Create('NaN cannot be written as a JSON number');
  if (Text = 'INF') or (Text = '-INF') then
    raise EJSONException.Create(Text + ' cannot be written as a JSON number');
  WriteScalar(Text);
end;

procedure TJsonTextWriter.WriteValue(Value: Double);
begin
  WriteReal(FloatToStr(Value));
end;

procedure TJsonTextWriter.WriteValue(Value: Single);
begin
  WriteReal(FloatToStr(Value));
end;

procedure TJsonTextWriter.WriteValue(Value: Currency);
begin
  var Boxed := TValue.From<Currency>(Value);
  WriteScalar(Boxed.ToString);
end;

procedure TJsonTextWriter.WriteValue(Value: Boolean);
begin
  if Value then
    WriteScalar('true')
  else
    WriteScalar('false');
end;

procedure TJsonTextWriter.WriteNull;
begin
  WriteScalar('null');
end;

procedure TJsonTextWriter.WriteNumber(const Text: string);
begin
  var Number := Default(TJsonNumberSyntax);
  for var C in Text do
    if not Number.Scan(Ord(C)) then
      raise EJSONException.Create('''' + Text + ''' is not a valid JSON number');
  if Number.Token = TJsonToken.None then
    raise EJSONException.Create('''' + Text + ''' is not a valid JSON number');
  WriteScalar(Text);
end;
