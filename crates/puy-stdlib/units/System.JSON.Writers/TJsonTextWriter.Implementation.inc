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
  FDirect := (FTextWriter = nil) and (FStream = nil);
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
  if FDirect then
    FBuffer := FBuffer + Text
  else if Length(FBuffer) + Length(Text) < 4096 then
    FBuffer := FBuffer + Text
  else
    AppendChunks(Text);
end;

// Appends to the buffer of a text writer or a stream, draining it every 4096 code units.
procedure TJsonTextWriter.AppendChunks(const Text: string);
begin
  var Index := 1;
  var Count := Length(Text);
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

const
  // The bits of a frame of TJsonTextWriter: an object (not an array), and one with items
  JsonFrameObject = 1;
  JsonFrameItems = 2;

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

// Checks that a value can be written here and records it. Returns True when a comma goes
// before the value and the caller is to write it (compact formatting); indented formatting
// writes the comma and the line break here.
function TJsonTextWriter.BeforeValue: Boolean;
begin
  Result := False;
  if FDepth = 0 then
  begin
    if FRootWritten then
      raise EJSONException.Create('the top-level value is already written');
    FRootWritten := True;
    Exit;
  end;
  var Frame := FFrames[FDepth - 1];
  if Frame and JsonFrameObject <> 0 then
  begin
    if not FHasName then
      raise EJSONException.Create('a property name is expected');
    FHasName := False;
  end
  else if FFormatting = TJsonFormatting.Indented then
  begin
    if Frame and JsonFrameItems <> 0 then
      Append(',');
    NewLine(FDepth);
  end
  else
    Result := Frame and JsonFrameItems <> 0;
  FFrames[FDepth - 1] := Frame or JsonFrameItems;
end;

// The key Name as it is written in compact formatting ("Name": with a comma before it when
// Comma). The keys of the records of an array repeat, so the last key of each slot of a small
// table (chosen by the length and the first character) is kept with its forms.
function TJsonTextWriter.KeyText(const Name: string; Comma: Boolean): string;
begin
  var Slot := Length(Name) and 63;
  if Name <> '' then
    Slot := (Slot * 7 + Ord(Name[1])) and 63;
  var Form := Slot * 4 + Ord(Comma) * 2 + Ord(FEscapeNonAscii);
  if Length(FKeys) = 0 then
  begin
    SetLength(FKeys, 64);
    SetLength(FKeyForms, 256);
  end
  else if FKeys[Slot] = Name then
  begin
    Result := FKeyForms[Form];
    if Result <> '' then
      Exit;
  end;
  if FKeys[Slot] <> Name then
  begin
    FKeys[Slot] := Name;
    for var I := Slot * 4 to Slot * 4 + 3 do
      FKeyForms[I] := '';
  end;
  Result := JsonQuote(Name, FEscapeNonAscii, Comma, True);
  FKeyForms[Form] := Result;
end;

procedure TJsonTextWriter.WritePropertyName(const Name: string);
begin
  if (FDepth = 0) or (FFrames[FDepth - 1] and JsonFrameObject = 0) or FHasName then
    raise EJSONException.Create('a property name is not allowed here');
  var Comma := FFrames[FDepth - 1] and JsonFrameItems <> 0;
  if FFormatting = TJsonFormatting.Indented then
  begin
    if Comma then
      Append(',');
    NewLine(FDepth);
    Append(JsonQuote(Name, FEscapeNonAscii, False, False));
    Append(': ');
  end
  else if FDirect then
    FBuffer := FBuffer + KeyText(Name, Comma)
  else
    Append(KeyText(Name, Comma));
  FHasName := True;
end;

procedure TJsonTextWriter.StartContainer(IsObject: Boolean; const Opening, CommaOpening: string);
begin
  var Limit := JsonDepthLimit(FMaxDepth);
  if FDepth >= Limit then
    raise EJSONException.Create(JsonDepthError(Limit));
  if BeforeValue then
    Append(CommaOpening)
  else
    Append(Opening);
  if FDepth = Length(FFrames) then
    SetLength(FFrames, FDepth * 2 + 8);
  if IsObject then
    FFrames[FDepth] := JsonFrameObject
  else
    FFrames[FDepth] := 0;
  Inc(FDepth);
end;

procedure TJsonTextWriter.EndContainer(IsObject: Boolean; const Closing, MethodName: string);
begin
  if FDepth = 0 then
    raise EJSONException.Create(MethodName + ' does not match: nothing is open');
  var Frame := FFrames[FDepth - 1];
  var FrameIsObject := Frame and JsonFrameObject <> 0;
  if (FrameIsObject <> IsObject) or (FrameIsObject and FHasName) then
  begin
    var Kind := 'array';
    if FrameIsObject then
      Kind := 'object';
    raise EJSONException.Create(MethodName + ' does not match the open ' + Kind);
  end;
  Dec(FDepth);
  if Frame and JsonFrameItems <> 0 then
    NewLine(FDepth);
  Append(Closing);
  if FDepth = 0 then
    Flush;
end;

procedure TJsonTextWriter.WriteStartObject;
begin
  StartContainer(True, '{', ',{');
end;

procedure TJsonTextWriter.WriteEndObject;
begin
  EndContainer(True, '}', 'WriteEndObject');
end;

procedure TJsonTextWriter.WriteStartArray;
begin
  StartContainer(False, '[', ',[');
end;

procedure TJsonTextWriter.WriteEndArray;
begin
  EndContainer(False, ']', 'WriteEndArray');
end;

procedure TJsonTextWriter.WriteScalar(const Text: string);
begin
  if FDirect then
  begin
    if BeforeValue then
      FBuffer := FBuffer + ',';
    FBuffer := FBuffer + Text;
    Exit;
  end;
  if BeforeValue then
    Append(',');
  Append(Text);
  if FDepth = 0 then
    Flush;
end;

procedure TJsonTextWriter.WriteValue(const Value: string);
begin
  // BeforeValue first: in indented formatting it writes the line break
  var Comma := BeforeValue;
  if FDirect then
  begin
    FBuffer := FBuffer + JsonQuote(Value, FEscapeNonAscii, Comma, False);
    Exit;
  end;
  Append(JsonQuote(Value, FEscapeNonAscii, Comma, False));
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
  // Only NaN and the infinities give a nonzero difference
  if Value - Value <> 0 then
    WriteReal(FloatToStr(Value))
  else
    WriteScalar(FloatToStr(Value));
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
