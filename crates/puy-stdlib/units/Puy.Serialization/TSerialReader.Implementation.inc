constructor TSerialReader.Create(const Options: TSerialOptions);
begin
  inherited Create;
  FOptions := Options;
end;

function TSerialReader.GetErrors: TArray<TSerialError>;
begin
  Result := Copy(FErrors, 0, FErrorCount);
end;

procedure TSerialReader.Entered(IsObject: Boolean);
begin
  if FDepth = Length(FFrames) then
    SetLength(FFrames, FDepth + 1);
  FFrames[FDepth].IsObject := IsObject;
  FFrames[FDepth].Index := -1;
  FFrames[FDepth].HasName := False;
  Inc(FDepth);
end;

procedure TSerialReader.Named(const Name: string);
begin
  if FDepth = 0 then
  begin
    FHasRootName := True;
    FRootName := Name;
    Exit;
  end;
  FFrames[FDepth - 1].HasName := True;
  FFrames[FDepth - 1].Name := Name;
end;

procedure TSerialReader.NextIndex;
begin
  if FDepth = 0 then
    Exit;
  Inc(FFrames[FDepth - 1].Index);
  FFrames[FDepth - 1].HasName := False;
end;

procedure TSerialReader.Left;
begin
  if FDepth = 0 then
    Exit;
  Dec(FDepth);
  FFrames[FDepth].Name := '';
end;

function TSerialReader.InObject: Boolean;
begin
  Result := (FDepth > 0) and FFrames[FDepth - 1].IsObject;
end;

function TSerialReader.InArray: Boolean;
begin
  Result := (FDepth > 0) and not FFrames[FDepth - 1].IsObject;
end;

function TSerialReader.PathOf(Count: Integer): string;
begin
  Result := '';
  if FHasRootName then
    Result := '/' + SerialPointerSegment(FRootName);
  for var I := 0 to Count - 1 do
    if FFrames[I].HasName then
      Result := Result + '/' + SerialPointerSegment(FFrames[I].Name)
    else if FFrames[I].Index >= 0 then
      Result := Result + '/' + IntToStr(FFrames[I].Index);
end;

function TSerialReader.GetPath: string;
begin
  Result := PathOf(FDepth);
end;

function TSerialReader.ChildPath(const Name: string): string;
begin
  Result := '/' + SerialPointerSegment(Name);
  if FDepth > 0 then
    Result := PathOf(FDepth - 1) + Result;
end;

function TSerialReader.ChildPath(Index: Int64): string;
begin
  Result := '/' + IntToStr(Index);
  if FDepth > 0 then
    Result := PathOf(FDepth - 1) + Result;
end;

procedure TSerialReader.AddError(Kind: TSerialErrorKind; const Path, Message: string);
begin
  if FErrorCount = Length(FErrors) then
    SetLength(FErrors, FErrorCount * 2 + 4);
  FErrors[FErrorCount] := TSerialError.Create(Path, Kind, Message);
  Inc(FErrorCount);
  var Limit := FOptions.MaxErrors;
  if Limit <= 0 then
    Limit := 100;
  if FErrorCount >= Limit then
    raise ESerializationError.Create(GetErrors, True);
end;

function TSerialReader.ErrorsAnd(const Error: TSerialError): TArray<TSerialError>;
begin
  Result := GetErrors;
  SetLength(Result, Length(Result) + 1);
  Result[High(Result)] := Error;
end;

procedure TSerialReader.Finish;
begin
  if FErrorCount > 0 then
    raise ESerializationError.Create(GetErrors);
end;

class function TSerialReader.TryParseInteger(
  const Text: string;
  out Negative: Boolean;
  out Magnitude: UInt64
): Boolean;
begin
  Result := SerialTryParseInteger(Text, Negative, Magnitude);
end;

class function TSerialReader.IsIntegerText(const Text: string): Boolean;
begin
  Result := SerialIsIntegerText(Text);
end;

class function TSerialReader.IsNumberText(const Text: string): Boolean;
begin
  Result := SerialIsNumberText(Text);
end;

class function TSerialReader.TryParseCurrency(const Text: string; out V: Currency): Boolean;
begin
  Result := TSerialRules.TryDecimalToCurrency(Text, False, V);
end;

class function TSerialReader.ShownValue(const S: string): string;
begin
  Result := SerialShownValue(S);
end;
