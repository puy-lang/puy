{ TTomlSerialWriter }

constructor TTomlSerialWriter.Create(const Options: TSerialOptions);
begin
  inherited Create(Options);
end;

procedure TTomlSerialWriter.InvalidCall(const Reason: string);
begin
  raise ESerializationError.Create(
    [
      TSerialError.Create(
        Path,
        TSerialErrorKind.sekInvalidValue,
        'invalid writer call: ' + Reason
      )
    ]
  );
end;

// Puts V where the next value goes: the top-level table, the value of the name just written,
// or the next element.
procedure TTomlSerialWriter.Add(const V: TTomlValue);
begin
  if FDepth = 0 then
  begin
    if FDone then
      InvalidCall('the top-level value is already written');
    if V.Kind <> TTomlKind.tkTable then
      Fail(
        TSerialErrorKind.sekTypeMismatch,
        'the top-level value of a TOML document must be ' +
            'a table, not ' + V.KindName
      );
    FRoot := TTomlTable(V);
    FDone := True;
    Exit;
  end;
  var Top := FStack[FDepth - 1];
  if Top.Kind = TTomlKind.tkTable then
  begin
    if FNames[FDepth - 1] = '' then
      InvalidCall('a value in an object follows its name');
    // The name is kept with a mark in front, so that an empty name is told from none
    TTomlTable(Top).Values[Copy(FNames[FDepth - 1], 2, Length(FNames[FDepth - 1]) - 1)] := V;
    FNames[FDepth - 1] := '';
  end
  else
    TTomlArray(Top).Add(V);
end;

procedure TTomlSerialWriter.Push(const V: TTomlValue);
begin
  Add(V);
  if FDepth = Length(FStack) then
  begin
    SetLength(FStack, FDepth * 2 + 4);
    SetLength(FNames, FDepth * 2 + 4);
  end;
  FStack[FDepth] := V;
  FNames[FDepth] := '';
  Inc(FDepth);
end;

procedure TTomlSerialWriter.Pop(IsObject: Boolean);
begin
  if (FDepth = 0) or ((FStack[FDepth - 1].Kind = TTomlKind.tkTable) <> IsObject) then
  begin
    if IsObject then
      InvalidCall('there is no object to end')
    else
      InvalidCall('there is no array to end');
  end;
  if FNames[FDepth - 1] <> '' then
    InvalidCall('a name is written without its value');
  Dec(FDepth);
  FStack[FDepth] := nil;
end;

procedure TTomlSerialWriter.BeginObject(const TypeName: string);
begin
  CheckDepth;
  Push(TTomlTable.Create);
  Opened(True);
end;

procedure TTomlSerialWriter.WriteName(const Name: string);
begin
  if (FDepth = 0) or (FStack[FDepth - 1].Kind <> TTomlKind.tkTable) then
    InvalidCall('a name is written only in an object');
  if FNames[FDepth - 1] <> '' then
    InvalidCall('a name is written without its value');
  FNames[FDepth - 1] := '.' + Name;
  Named(Name);
end;

procedure TTomlSerialWriter.EndObject;
begin
  Pop(True);
  Closed;
end;

procedure TTomlSerialWriter.BeginArray(Count: Int64);
begin
  CheckDepth;
  Push(TTomlArray.Create);
  Opened(False);
end;

procedure TTomlSerialWriter.EndArray;
begin
  Pop(False);
  Closed;
end;

// TOML has no null: a member written as null is left out of its table; null elsewhere is an
// error.
procedure TTomlSerialWriter.WriteNull;
begin
  if FDepth = 0 then
    Fail(
      TSerialErrorKind.sekTypeMismatch,
      'the top-level value of a TOML document must be ' +
          'a table, not null'
    );
  if FStack[FDepth - 1].Kind <> TTomlKind.tkTable then
    Fail(TSerialErrorKind.sekInvalidValue, 'a TOML array cannot hold null');
  if FNames[FDepth - 1] = '' then
    InvalidCall('a value in an object follows its name');
  FNames[FDepth - 1] := '';
  Written;
end;

procedure TTomlSerialWriter.WriteBoolean(V: Boolean);
begin
  Add(TTomlBoolean.Create(V));
  Written;
end;

procedure TTomlSerialWriter.WriteInt64(V: Int64);
begin
  Add(TTomlInteger.Create(V));
  Written;
end;

procedure TTomlSerialWriter.WriteUInt64(V: UInt64);
begin
  if V <= UInt64(High(Int64)) then
    WriteInt64(Int64(V))
  else if Options.LargeIntegersAsString then
    WriteString(IntToStr(V))
  else
    Fail(TSerialErrorKind.sekOutOfRange, IntToStr(V) + ' is out of range for a TOML integer');
end;

procedure TTomlSerialWriter.WriteDouble(V: Double);
begin
  Add(TTomlFloat.Create(V));
  Written;
end;

// The Double of the shortest digits of V, so that 0.1 is written as 0.1.
procedure TTomlSerialWriter.WriteSingle(V: Single);
begin
  if IsNan(V) or IsInfinite(V) then
    WriteDouble(V)
  else
    WriteDouble(StrToFloat(FloatToStr(V)));
end;

// The Double of V, when the reader turns it back into V; a Double tells four decimal places
// apart only below 2^39 in magnitude, so larger values may not come back. Whether the value is
// in range does not change the error.
{$WARN unused-variable OFF}
procedure TTomlSerialWriter.WriteCurrency(V: Currency);
begin
  var D: Double := V;
  var Back: Currency := 0;
  var InRange: Boolean;
  if not TSerialRules.TryFloatToCurrency(D, Back, InRange) or (Back <> V) then
    Fail(
      TSerialErrorKind.sekOutOfRange,
      TValue.From<Currency>(V).ToString + ' cannot be represented exactly as a TOML float'
    );
  WriteDouble(D);
end;
{$WARN unused-variable DEFAULT}

procedure TTomlSerialWriter.WriteString(const V: string);
begin
  Add(TTomlString.Create(V));
  Written;
end;

procedure TTomlSerialWriter.WriteBytes(const V: TBytes);
begin
  WriteString(TNetEncoding.Base64.EncodeBytesToString(V));
end;

procedure TTomlSerialWriter.WriteDateTime(V: TDateTime);
begin
  // Raises the error of the years outside 1 to 9999 at Path
  DateTimeText(V);
  Add(TTomlDateTime.FromDateTime(V));
  Written;
end;

procedure TTomlSerialWriter.WriteInstant(V: TInstant);
begin
  Add(TTomlDateTime.FromInstant(V));
  Written;
end;

procedure TTomlSerialWriter.WriteEnum(const Name: string; Ordinal: Int64);
begin
  WriteString(Name);
end;

function TTomlSerialWriter.Format: TSerialFormat;
begin
  Result := TSerialFormat.sfToml;
end;

function TTomlSerialWriter.Table: TTomlTable;
begin
  if FDone and (FDepth = 0) then
    Result := FRoot
  else
    Result := nil;
end;
