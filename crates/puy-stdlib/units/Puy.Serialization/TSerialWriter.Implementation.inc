// The limit of the depth that MaxDepth sets (0 or less: 512).
function SerialDepthLimit(MaxDepth: Integer): Integer;
begin
  if MaxDepth <= 0 then
    Result := 512
  else
    Result := MaxDepth;
end;

function SerialDepthMessage(Limit: Integer): string;
begin
  Result := 'maximum nesting depth of ' + IntToStr(Limit) + ' exceeded';
end;

constructor TSerialWriter.Create(const Options: TSerialOptions);
begin
  inherited Create;
  FOptions := Options;
end;

procedure TSerialWriter.CheckDepth;
begin
  var Limit := SerialDepthLimit(FOptions.MaxDepth);
  if FDepth >= Limit then
    Fail(TSerialErrorKind.sekDepth, SerialDepthMessage(Limit));
end;

procedure TSerialWriter.Opened(IsObject: Boolean);
begin
  if FDepth = Length(FFrames) then
    SetLength(FFrames, FDepth + 1);
  FFrames[FDepth].IsObject := IsObject;
  FFrames[FDepth].Count := 0;
  FFrames[FDepth].HasName := False;
  Inc(FDepth);
end;

procedure TSerialWriter.Named(const Name: string);
begin
  if FDepth = 0 then
    Exit;
  FFrames[FDepth - 1].HasName := True;
  FFrames[FDepth - 1].Name := Name;
end;

procedure TSerialWriter.Written;
begin
  if FDepth = 0 then
    Exit;
  var Top := FDepth - 1;
  FFrames[Top].HasName := False;
  if not FFrames[Top].IsObject then
    Inc(FFrames[Top].Count);
end;

procedure TSerialWriter.Closed;
begin
  if FDepth = 0 then
    Exit;
  Dec(FDepth);
  FFrames[FDepth].Name := '';
  Written;
end;

function TSerialWriter.GetPath: string;
begin
  Result := '';
  for var I := 0 to FDepth - 1 do
    if FFrames[I].HasName then
      Result := Result + '/' + SerialPointerSegment(FFrames[I].Name)
    else if not FFrames[I].IsObject then
      Result := Result + '/' + IntToStr(FFrames[I].Count);
end;

procedure TSerialWriter.Fail(Kind: TSerialErrorKind; const Message: string);
begin
  SerialFail(Kind, GetPath, Message);
end;

function TSerialWriter.DateTimeText(V: TDateTime): string;
begin
  if not SerialTryDateTimeText(V, Result) then
    Fail(TSerialErrorKind.sekOutOfRange, SerialDateTimeRangeMessage(V));
end;

procedure TSerialWriter.WriteNumber(const Text: string);
begin
  var Negative: Boolean;
  var Magnitude: UInt64;
  if SerialTryParseInteger(Text, Negative, Magnitude) then
  begin
    if not Negative and (Magnitude <= UInt64(High(Int64))) then
    begin
      WriteInt64(Int64(Magnitude));
      Exit;
    end;
    if not Negative then
    begin
      WriteUInt64(Magnitude);
      Exit;
    end;
    if Magnitude <= UInt64(High(Int64)) then
    begin
      WriteInt64(-Int64(Magnitude));
      Exit;
    end;
    if Magnitude = UInt64(High(Int64)) + 1 then
    begin
      WriteInt64(Low(Int64));
      Exit;
    end;
  end;
  WriteDouble(StrToFloat(Text));
end;
