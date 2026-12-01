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
  FFrames[FDepth].Path := FPath;
  FFrames[FDepth].Index := -1;
  Inc(FDepth);
end;

procedure TSerialReader.Named(const Name: string);
begin
  FPath := ChildPath(Name);
end;

procedure TSerialReader.NextIndex;
begin
  if FDepth = 0 then
    Exit;
  Inc(FFrames[FDepth - 1].Index);
  FPath := ChildPath(FFrames[FDepth - 1].Index);
end;

procedure TSerialReader.Left;
begin
  if FDepth = 0 then
    Exit;
  Dec(FDepth);
  FPath := FFrames[FDepth].Path;
end;

function TSerialReader.InObject: Boolean;
begin
  Result := (FDepth > 0) and FFrames[FDepth - 1].IsObject;
end;

function TSerialReader.InArray: Boolean;
begin
  Result := (FDepth > 0) and not FFrames[FDepth - 1].IsObject;
end;

function TSerialReader.ChildPath(const Name: string): string;
begin
  Result := '/' + SerialPointerSegment(Name);
  if FDepth > 0 then
    Result := FFrames[FDepth - 1].Path + Result;
end;

function TSerialReader.ChildPath(Index: Int64): string;
begin
  Result := '/' + IntToStr(Index);
  if FDepth > 0 then
    Result := FFrames[FDepth - 1].Path + Result;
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

class function TSerialReader.TryParseInteger(const Text: string; out Negative: Boolean;
  out Magnitude: UInt64): Boolean;
begin
  Result := SerialTryParseInteger(Text, Negative, Magnitude);
end;

class function TSerialReader.IsIntegerText(const Text: string): Boolean;
begin
  Result := SerialIsIntegerText(Text);
end;

class function TSerialReader.ShownValue(const S: string): string;
begin
  Result := SerialShownValue(S);
end;
