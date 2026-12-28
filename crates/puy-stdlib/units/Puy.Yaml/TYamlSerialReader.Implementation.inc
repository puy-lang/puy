{ TYamlSerialReader }

// nil is read as null.
constructor TYamlSerialReader.Create(const Value: TYamlValue; const Options: TSerialOptions);
begin
  inherited Create(Options);
  if Value = nil then
    FCurrent := TYamlNull.Create
  else
    FCurrent := Value;
  FHasCurrent := True;
end;

procedure TYamlSerialReader.InvalidCall(const Reason: string);
begin
  raise ESerializationError.Create([
    TSerialError.Create(
      Path,
      TSerialErrorKind.sekInvalidValue,
      'invalid reader call: ' + Reason
    )
  ]);
end;

function TYamlSerialReader.Current: TYamlValue;
begin
  if not FHasCurrent then
    InvalidCall('there is no value to read here');
  Result := FCurrent;
end;

procedure TYamlSerialReader.Consume;
begin
  FHasCurrent := False;
  FCurrent := nil;
end;

procedure TYamlSerialReader.Enter(const V: TYamlValue);
begin
  var Limit := Options.MaxDepth;
  if Limit <= 0 then
    Limit := 512;
  if FDepth >= Limit then
    raise ESerializationError.Create(
      ErrorsAnd(
        TSerialError.Create(
          Path,
          TSerialErrorKind.sekDepth,
          'maximum nesting depth of ' + IntToStr(Limit) + ' exceeded'
        )
      )
    );
  if FDepth = Length(FContainers) then
  begin
    SetLength(FContainers, FDepth * 2 + 4);
    SetLength(FPositions, FDepth * 2 + 4);
  end;
  FContainers[FDepth] := V;
  FPositions[FDepth] := 0;
  Inc(FDepth);
  Consume;
  Entered(V.Kind = TYamlKind.ykMapping);
end;

procedure TYamlSerialReader.Leave;
begin
  Dec(FDepth);
  FContainers[FDepth] := nil;
  Left;
end;

// Records that the next value is not the one expected, skips it and returns False.
function TYamlSerialReader.Mismatch(const Expected: string): Boolean;
begin
  AddError(
    TSerialErrorKind.sekTypeMismatch,
    Path,
    'expected ' + Expected + ' but found ' +
        Current.KindName
  );
  Skip;
  Result := False;
end;

function TYamlSerialReader.OutOfRange(const Text, TypeName: string): Boolean;
begin
  AddError(
    TSerialErrorKind.sekOutOfRange,
    Path,
    ShownValue(Text) + ' is out of range for `' +
        TypeName + '`'
  );
  Skip;
  Result := False;
end;

function TYamlSerialReader.Invalid(const Message: string): Boolean;
begin
  AddError(TSerialErrorKind.sekInvalidValue, Path, Message);
  Skip;
  Result := False;
end;

function TYamlSerialReader.Peek: TSerialKind;
begin
  case Current.Kind of
    TYamlKind.ykNull: Result := TSerialKind.skNull;
    TYamlKind.ykMapping: Result := TSerialKind.skObject;
    TYamlKind.ykSequence: Result := TSerialKind.skArray;
    TYamlKind.ykInteger, TYamlKind.ykFloat: Result := TSerialKind.skNumber;
    TYamlKind.ykBoolean: Result := TSerialKind.skBoolean;
  else
    Result := TSerialKind.skString;
  end;
end;

function TYamlSerialReader.BeginObject: Boolean;
begin
  if Current.Kind <> TYamlKind.ykMapping then
    Exit(Mismatch('a mapping'));
  Enter(FCurrent);
  Result := True;
end;

function TYamlSerialReader.NextName(out Name: string): Boolean;
begin
  Name := '';
  if not InObject or FHasCurrent then
    InvalidCall('a key is read only in an object, after the value of the key before');
  var M := TYamlMapping(FContainers[FDepth - 1]);
  var I := FPositions[FDepth - 1];
  if I >= M.Count then
  begin
    Leave;
    Exit(False);
  end;
  var Pair := M.Pairs[I];
  FPositions[FDepth - 1] := I + 1;
  Name := Pair.Key;
  FCurrent := Pair.Value;
  FHasCurrent := True;
  Named(Name);
  Result := True;
end;

function TYamlSerialReader.BeginArray: Boolean;
begin
  if Current.Kind <> TYamlKind.ykSequence then
    Exit(Mismatch('a sequence'));
  Enter(FCurrent);
  Result := True;
end;

function TYamlSerialReader.NextElement: Boolean;
begin
  if not InArray or FHasCurrent then
    InvalidCall('an element is read only in an array, after the element before');
  var S := TYamlSequence(FContainers[FDepth - 1]);
  var I := FPositions[FDepth - 1];
  if I >= S.Count then
  begin
    Leave;
    Exit(False);
  end;
  FPositions[FDepth - 1] := I + 1;
  FCurrent := S[I];
  FHasCurrent := True;
  NextIndex;
  Result := True;
end;

function TYamlSerialReader.TryReadNull: Boolean;
begin
  Result := FHasCurrent and FCurrent.IsNull;
  if Result then
    Consume;
end;

function TYamlSerialReader.ReadBoolean(out V: Boolean): Boolean;
begin
  V := False;
  if Current.Kind <> TYamlKind.ykBoolean then
    Exit(Mismatch('a boolean'));
  V := TYamlBoolean(FCurrent).Value;
  Consume;
  Result := True;
end;

// The sign and magnitude of the next value: an integer, or with LargeIntegersAsString a string
// of the form of a JSON integer; False (the error recorded) for the others.
function TYamlSerialReader.LargeInteger(out Negative: Boolean; out Magnitude: UInt64): Boolean;
begin
  Negative := False;
  Magnitude := 0;
  if Current.Kind = TYamlKind.ykInteger then
  begin
    var I := TYamlInteger(FCurrent).Value;
    Negative := I < 0;
    if I = Low(Int64) then
      Magnitude := UInt64(High(Int64)) + 1
    else
      Magnitude := UInt64(Abs(I));
    Exit(True);
  end;
  if Options.LargeIntegersAsString and (FCurrent.Kind = TYamlKind.ykString) and
      IsIntegerText(TYamlString(FCurrent).Value) then
  begin
    var Text := TYamlString(FCurrent).Value;
    if not TryParseInteger(Text, Negative, Magnitude) then
      Exit(OutOfRange(Text, 'UInt64'));
    Exit(True);
  end;
  Result := Mismatch('an integer');
end;

function TYamlSerialReader.ReadInt64(out V: Int64): Boolean;
begin
  V := 0;
  var Negative: Boolean;
  var Magnitude: UInt64;
  if not LargeInteger(Negative, Magnitude) then
    Exit(False);
  if not Negative and (Magnitude <= UInt64(High(Int64))) then
    V := Int64(Magnitude)
  else if Negative and (Magnitude <= UInt64(High(Int64))) then
    V := -Int64(Magnitude)
  else if Negative and (Magnitude = UInt64(High(Int64)) + 1) then
    V := Low(Int64)
  else
    Exit(OutOfRange(TYamlString(FCurrent).Value, 'Int64'));
  Consume;
  Result := True;
end;

function TYamlSerialReader.ReadUInt64(out V: UInt64): Boolean;
begin
  V := 0;
  var Negative: Boolean;
  var Magnitude: UInt64;
  if not LargeInteger(Negative, Magnitude) then
    Exit(False);
  if Negative and (Magnitude <> 0) then
  begin
    if FCurrent.Kind = TYamlKind.ykInteger then
      Exit(OutOfRange(IntToStr(TYamlInteger(FCurrent).Value), 'UInt64'));
    Exit(OutOfRange(TYamlString(FCurrent).Value, 'UInt64'));
  end;
  V := Magnitude;
  Consume;
  Result := True;
end;

function TYamlSerialReader.ReadDouble(out V: Double): Boolean;
begin
  V := 0;
  if not (Current.Kind in [TYamlKind.ykInteger, TYamlKind.ykFloat]) then
    Exit(Mismatch('a float'));
  V := FCurrent.AsDouble;
  Consume;
  Result := True;
end;

function TYamlSerialReader.ReadSingle(out V: Single): Boolean;
begin
  V := 0;
  if not (Current.Kind in [TYamlKind.ykInteger, TYamlKind.ykFloat]) then
    Exit(Mismatch('a float'));
  var D := FCurrent.AsDouble;
  var S: Single := D;
  if IsInfinite(S) and not IsInfinite(D) then
    Exit(OutOfRange(YamlFloatText(D), 'Single'));
  V := S;
  Consume;
  Result := True;
end;

function TYamlSerialReader.ReadCurrency(out V: Currency): Boolean;
begin
  V := 0;
  case Current.Kind of
    TYamlKind.ykInteger:
    begin
      var I := TYamlInteger(FCurrent).Value;
      if (I > 922337203685477) or (I < -922337203685477) then
        Exit(OutOfRange(IntToStr(I), 'Currency'));
      V := I;
    end;
    TYamlKind.ykFloat:
    begin
      var D := TYamlFloat(FCurrent).Value;
      var InRange: Boolean;
      if not TSerialRules.TryFloatToCurrency(D, V, InRange) then
      begin
        var Text := YamlFloatText(D);
        if not InRange then
          Exit(OutOfRange(Text, 'Currency'));
        AddError(
          TSerialErrorKind.sekOutOfRange,
          Path,
          ShownValue(Text) + ' cannot be represented as `Currency`'
        );
        Skip;
        Exit(False);
      end;
    end;
  else
    Exit(Mismatch('a float'));
  end;
  Consume;
  Result := True;
end;

function TYamlSerialReader.ReadString(out V: string): Boolean;
begin
  V := '';
  if Current.Kind <> TYamlKind.ykString then
    Exit(Mismatch('a string'));
  V := TYamlString(FCurrent).Value;
  Consume;
  Result := True;
end;

function TYamlSerialReader.ReadBytes(out V: TBytes): Boolean;
begin
  V := nil;
  if Current.Kind <> TYamlKind.ykString then
    Exit(Mismatch('a string'));
  var Message := '';
  try
    V := TNetEncoding.Base64.DecodeStringToBytes(TYamlString(FCurrent).Value);
  except
    on E: EEncodingError do
      Message := 'invalid Base64: ' + E.Message;
  end;
  if Message <> '' then
  begin
    V := nil;
    Exit(Invalid(Message));
  end;
  Consume;
  Result := True;
end;

function TYamlSerialReader.ReadDateTime(out V: TDateTime): Boolean;
begin
  V := 0;
  if Current.Kind <> TYamlKind.ykString then
    Exit(Mismatch('a string'));
  var Text := TYamlString(FCurrent).Value;
  if not TSerialRules.TryStringToDateTime(Text, V) then
  begin
    V := 0;
    Exit(Invalid('''' + ShownValue(Text) + ''' is not a valid date and time'));
  end;
  Consume;
  Result := True;
end;

function TYamlSerialReader.ReadInstant(out V: TInstant): Boolean;
begin
  V := Default(TInstant);
  if Current.Kind <> TYamlKind.ykString then
    Exit(Mismatch('a string'));
  var Text := TYamlString(FCurrent).Value;
  if not TInstant.TryParse(Text, V) then
  begin
    V := Default(TInstant);
    Exit(Invalid('''' + ShownValue(Text) + ''' is not a valid RFC 3339 date and time'));
  end;
  Consume;
  Result := True;
end;

function TYamlSerialReader.ReadNumberText(out Text: string): Boolean;
begin
  Text := '';
  case Current.Kind of
    TYamlKind.ykInteger: Text := IntToStr(TYamlInteger(FCurrent).Value);
    TYamlKind.ykFloat: Text := YamlFloatText(TYamlFloat(FCurrent).Value);
  else
    Exit(Mismatch('a float'));
  end;
  Consume;
  Result := True;
end;

function TYamlSerialReader.PeekObjectKey(const Key: string; out Value: string): Boolean;
begin
  Value := '';
  if Current.Kind <> TYamlKind.ykMapping then
    Exit(False);
  var V := TYamlMapping(FCurrent).Values[Key];
  if (V = nil) or (V.Kind <> TYamlKind.ykString) then
    Exit(False);
  Value := TYamlString(V).Value;
  Result := True;
end;

procedure TYamlSerialReader.Skip;
begin
  if not FHasCurrent then
    InvalidCall('there is no value to skip here');
  Consume;
end;

procedure TYamlSerialReader.Finish;
begin
  if FHasCurrent or (FDepth > 0) then
    InvalidCall('the value is not read to its end');
  inherited Finish;
end;

function TYamlSerialReader.Format: TSerialFormat;
begin
  Result := TSerialFormat.sfYaml;
end;
