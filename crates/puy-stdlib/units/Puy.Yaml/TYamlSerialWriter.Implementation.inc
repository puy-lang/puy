{ TYamlSerialWriter }

constructor TYamlSerialWriter.Create(const Options: TSerialOptions);
begin
  inherited Create(Options);
end;

procedure TYamlSerialWriter.InvalidCall(const Reason: string);
begin
  raise ESerializationError.Create([
    TSerialError.Create(
      Path,
      TSerialErrorKind.sekInvalidValue,
      'invalid writer call: ' + Reason
    )
  ]);
end;

// Puts V where the next value goes: the top-level value, the value of the name just written, or
// the next element.
procedure TYamlSerialWriter.Add(const V: TYamlValue);
begin
  if FDepth = 0 then
  begin
    if FRoot <> nil then
      InvalidCall('the top-level value is already written');
    FRoot := V;
    Exit;
  end;
  var Top := FStack[FDepth - 1];
  if Top.Kind = TYamlKind.ykMapping then
  begin
    if not FHasName then
      InvalidCall('a value in an object follows its name');
    TYamlMapping(Top).Values[FName] := V;
    FHasName := False;
  end
  else
    TYamlSequence(Top).Add(V);
end;

procedure TYamlSerialWriter.Push(const V: TYamlValue);
begin
  Add(V);
  if FDepth = Length(FStack) then
    SetLength(FStack, FDepth * 2 + 4);
  FStack[FDepth] := V;
  Inc(FDepth);
end;

procedure TYamlSerialWriter.Pop(IsObject: Boolean);
begin
  if (FDepth = 0) or ((FStack[FDepth - 1].Kind = TYamlKind.ykMapping) <> IsObject) then
  begin
    if IsObject then
      InvalidCall('there is no object to end')
    else
      InvalidCall('there is no array to end');
  end;
  if FHasName then
    InvalidCall('a name is written without its value');
  Dec(FDepth);
  FStack[FDepth] := nil;
end;

procedure TYamlSerialWriter.BeginObject(const TypeName: string);
begin
  CheckDepth;
  Push(TYamlMapping.Create);
  Opened(True);
end;

procedure TYamlSerialWriter.WriteName(const Name: string);
begin
  if (FDepth = 0) or (FStack[FDepth - 1].Kind <> TYamlKind.ykMapping) then
    InvalidCall('a name is written only in an object');
  if FHasName then
    InvalidCall('a name is written without its value');
  FName := Name;
  FHasName := True;
  Named(Name);
end;

procedure TYamlSerialWriter.EndObject;
begin
  Pop(True);
  Closed;
end;

procedure TYamlSerialWriter.BeginArray(Count: Int64);
begin
  CheckDepth;
  Push(TYamlSequence.Create);
  Opened(False);
end;

procedure TYamlSerialWriter.EndArray;
begin
  Pop(False);
  Closed;
end;

procedure TYamlSerialWriter.WriteNull;
begin
  Add(TYamlNull.Create);
  Written;
end;

procedure TYamlSerialWriter.WriteBoolean(V: Boolean);
begin
  Add(TYamlBoolean.Create(V));
  Written;
end;

procedure TYamlSerialWriter.WriteInt64(V: Int64);
begin
  Add(TYamlInteger.Create(V));
  Written;
end;

procedure TYamlSerialWriter.WriteUInt64(V: UInt64);
begin
  if V <= UInt64(High(Int64)) then
    WriteInt64(Int64(V))
  else if Options.LargeIntegersAsString then
    WriteString(IntToStr(V))
  else
    Fail(TSerialErrorKind.sekOutOfRange, IntToStr(V) + ' is out of range for a YAML integer');
end;

procedure TYamlSerialWriter.WriteDouble(V: Double);
begin
  Add(TYamlFloat.Create(V));
  Written;
end;

procedure TYamlSerialWriter.WriteSingle(V: Single);
begin
  WriteDouble(TSerialRules.SingleToDouble(V));
end;

procedure TYamlSerialWriter.WriteCurrency(V: Currency);
begin
  var D: Double;
  if not TSerialRules.TryCurrencyToFloat(V, D) then
    Fail(
      TSerialErrorKind.sekOutOfRange,
      TValue.From<Currency>(V).ToString + ' cannot be represented exactly as a YAML float'
    );
  WriteDouble(D);
end;

procedure TYamlSerialWriter.WriteString(const V: string);
begin
  Add(TYamlString.Create(V));
  Written;
end;

procedure TYamlSerialWriter.WriteBytes(const V: TBytes);
begin
  WriteString(TNetEncoding.Base64.EncodeBytesToString(V));
end;

// YAML 1.2 has no date and time: the strings of Puy.Serialization 5.2.
procedure TYamlSerialWriter.WriteDateTime(V: TDateTime);
begin
  WriteString(DateTimeText(V));
end;

procedure TYamlSerialWriter.WriteInstant(V: TInstant);
begin
  WriteString(V.ToString);
end;

procedure TYamlSerialWriter.WriteEnum(const Name: string; Ordinal: Int64);
begin
  WriteString(Name);
end;

function TYamlSerialWriter.Format: TSerialFormat;
begin
  Result := TSerialFormat.sfYaml;
end;

function TYamlSerialWriter.Value: TYamlValue;
begin
  if FDepth = 0 then
    Result := FRoot
  else
    Result := nil;
end;
