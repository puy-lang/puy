{ TTomlSerialReader }

constructor TTomlSerialReader.Create(const Table: TTomlTable; const Options: TSerialOptions);
begin
  inherited Create(Options);
  if Table = nil then
    raise EArgumentException.Create('the table of a TTomlSerialReader is nil');
  FCurrent := Table;
  FHasCurrent := True;
end;

procedure TTomlSerialReader.InvalidCall(const Reason: string);
begin
  raise ESerializationError.Create(
    [
      TSerialError.Create(
        Path,
        TSerialErrorKind.sekInvalidValue,
        'invalid reader call: ' + Reason
      )
    ]
  );
end;

function TTomlSerialReader.Current: TTomlValue;
begin
  if not FHasCurrent then
    InvalidCall('there is no value to read here');
  Result := FCurrent;
end;

procedure TTomlSerialReader.Consume;
begin
  FHasCurrent := False;
  FCurrent := nil;
end;

procedure TTomlSerialReader.Enter(const V: TTomlValue);
begin
  if FDepth = Length(FContainers) then
  begin
    SetLength(FContainers, FDepth * 2 + 4);
    SetLength(FPositions, FDepth * 2 + 4);
  end;
  FContainers[FDepth] := V;
  FPositions[FDepth] := 0;
  Inc(FDepth);
  Consume;
  Entered(V.Kind = TTomlKind.tkTable);
end;

procedure TTomlSerialReader.Leave;
begin
  Dec(FDepth);
  FContainers[FDepth] := nil;
  Left;
end;

// Records that the next value is not the one expected, skips it and returns False.
function TTomlSerialReader.Mismatch(const Expected: string): Boolean;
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

function TTomlSerialReader.OutOfRange(const Text, TypeName: string): Boolean;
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

function TTomlSerialReader.Invalid(const Message: string): Boolean;
begin
  AddError(TSerialErrorKind.sekInvalidValue, Path, Message);
  Skip;
  Result := False;
end;

function TTomlSerialReader.Peek: TSerialKind;
begin
  case Current.Kind of
    TTomlKind.tkTable: Result := TSerialKind.skObject;
    TTomlKind.tkArray: Result := TSerialKind.skArray;
    TTomlKind.tkInteger, TTomlKind.tkFloat: Result := TSerialKind.skNumber;
    TTomlKind.tkBoolean: Result := TSerialKind.skBoolean;
  else
    // A string, and a date-time (the nearest kind; ReadDateTime and ReadInstant read it)
    Result := TSerialKind.skString;
  end;
end;

function TTomlSerialReader.BeginObject: Boolean;
begin
  if Current.Kind <> TTomlKind.tkTable then
    Exit(Mismatch('a table'));
  Enter(FCurrent);
  Result := True;
end;

function TTomlSerialReader.NextName(out Name: string): Boolean;
begin
  Name := '';
  if not InObject or FHasCurrent then
    InvalidCall('a key is read only in an object, after the value of the key before');
  var T := TTomlTable(FContainers[FDepth - 1]);
  var I := FPositions[FDepth - 1];
  if I >= T.Count then
  begin
    Leave;
    Exit(False);
  end;
  var Pair := T.Pairs[I];
  FPositions[FDepth - 1] := I + 1;
  Name := Pair.Key;
  FCurrent := Pair.Value;
  FHasCurrent := True;
  Named(Name);
  Result := True;
end;

function TTomlSerialReader.BeginArray: Boolean;
begin
  if Current.Kind <> TTomlKind.tkArray then
    Exit(Mismatch('an array'));
  Enter(FCurrent);
  Result := True;
end;

function TTomlSerialReader.NextElement: Boolean;
begin
  if not InArray or FHasCurrent then
    InvalidCall('an element is read only in an array, after the element before');
  var A := TTomlArray(FContainers[FDepth - 1]);
  var I := FPositions[FDepth - 1];
  if I >= A.Count then
  begin
    Leave;
    Exit(False);
  end;
  FPositions[FDepth - 1] := I + 1;
  FCurrent := A[I];
  FHasCurrent := True;
  NextIndex;
  Result := True;
end;

// TOML has no null: a member left out is read as missing (Puy.Serialization 6.1).
function TTomlSerialReader.TryReadNull: Boolean;
begin
  Result := False;
end;

function TTomlSerialReader.ReadBoolean(out V: Boolean): Boolean;
begin
  V := False;
  if Current.Kind <> TTomlKind.tkBoolean then
    Exit(Mismatch('a boolean'));
  V := TTomlBoolean(FCurrent).Value;
  Consume;
  Result := True;
end;

// The sign and magnitude of the next value: an integer, or with LargeIntegersAsString a string
// of the form of a JSON integer; False (the error recorded) for the others.
function TTomlSerialReader.LargeInteger(out Negative: Boolean; out Magnitude: UInt64): Boolean;
begin
  Negative := False;
  Magnitude := 0;
  if Current.Kind = TTomlKind.tkInteger then
  begin
    var I := TTomlInteger(FCurrent).Value;
    Negative := I < 0;
    if I = Low(Int64) then
      Magnitude := UInt64(High(Int64)) + 1
    else
      Magnitude := UInt64(Abs(I));
    Exit(True);
  end;
  if Options.LargeIntegersAsString and (FCurrent.Kind = TTomlKind.tkString) and
      IsIntegerText(TTomlString(FCurrent).Value) then
  begin
    var Text := TTomlString(FCurrent).Value;
    if not TryParseInteger(Text, Negative, Magnitude) then
      Exit(OutOfRange(Text, 'UInt64'));
    Exit(True);
  end;
  Result := Mismatch('an integer');
end;

function TTomlSerialReader.ReadInt64(out V: Int64): Boolean;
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
    Exit(OutOfRange(TTomlString(FCurrent).Value, 'Int64'));
  Consume;
  Result := True;
end;

function TTomlSerialReader.ReadUInt64(out V: UInt64): Boolean;
begin
  V := 0;
  var Negative: Boolean;
  var Magnitude: UInt64;
  if not LargeInteger(Negative, Magnitude) then
    Exit(False);
  if Negative and (Magnitude <> 0) then
  begin
    if FCurrent.Kind = TTomlKind.tkInteger then
      Exit(OutOfRange(IntToStr(TTomlInteger(FCurrent).Value), 'UInt64'));
    Exit(OutOfRange(TTomlString(FCurrent).Value, 'UInt64'));
  end;
  V := Magnitude;
  Consume;
  Result := True;
end;

function TTomlSerialReader.ReadDouble(out V: Double): Boolean;
begin
  V := 0;
  if not (Current.Kind in [TTomlKind.tkInteger, TTomlKind.tkFloat]) then
    Exit(Mismatch('a float'));
  V := FCurrent.AsDouble;
  Consume;
  Result := True;
end;

function TTomlSerialReader.ReadSingle(out V: Single): Boolean;
begin
  V := 0;
  if not (Current.Kind in [TTomlKind.tkInteger, TTomlKind.tkFloat]) then
    Exit(Mismatch('a float'));
  var D := FCurrent.AsDouble;
  var S: Single := D;
  if IsInfinite(S) and not IsInfinite(D) then
    Exit(OutOfRange(TomlFloatText(D), 'Single'));
  V := S;
  Consume;
  Result := True;
end;

function TTomlSerialReader.ReadCurrency(out V: Currency): Boolean;
begin
  V := 0;
  case Current.Kind of
    TTomlKind.tkInteger:
    begin
      var I := TTomlInteger(FCurrent).Value;
      if (I > 922337203685477) or (I < -922337203685477) then
        Exit(OutOfRange(IntToStr(I), 'Currency'));
      V := I;
    end;
    TTomlKind.tkFloat:
    begin
      // Exact when the float is the nearest Double to a number of at most four decimals
      var D := TTomlFloat(FCurrent).Value;
      var Text := TomlFloatText(D);
      if IsNan(D) or IsInfinite(D) or (Abs(D) >= 922337203685477.5807) then
        Exit(OutOfRange(Text, 'Currency'));
      var C: Currency := D;
      if Double(C) <> D then
      begin
        AddError(
          TSerialErrorKind.sekOutOfRange,
          Path,
          ShownValue(Text) +
              ' cannot be represented as `Currency`'
        );
        Skip;
        Exit(False);
      end;
      V := C;
    end;
  else
    Exit(Mismatch('a float'));
  end;
  Consume;
  Result := True;
end;

function TTomlSerialReader.ReadString(out V: string): Boolean;
begin
  V := '';
  if Current.Kind <> TTomlKind.tkString then
    Exit(Mismatch('a string'));
  V := TTomlString(FCurrent).Value;
  Consume;
  Result := True;
end;

function TTomlSerialReader.ReadBytes(out V: TBytes): Boolean;
begin
  V := nil;
  if Current.Kind <> TTomlKind.tkString then
    Exit(Mismatch('a string'));
  var Message := '';
  try
    V := TNetEncoding.Base64.DecodeStringToBytes(TTomlString(FCurrent).Value);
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

function TTomlSerialReader.ReadDateTime(out V: TDateTime): Boolean;
begin
  V := 0;
  if (Current.Kind <> TTomlKind.tkDateTime) or
      (TTomlDateTime(FCurrent).DateTimeKind =
      TTomlDateTimeKind.dkOffsetDateTime) then
    Exit(Mismatch('a local date-time'));
  if TTomlDateTime(FCurrent).Year = 0 then
    if TTomlDateTime(FCurrent).DateTimeKind <> TTomlDateTimeKind.dkLocalTime then
      Exit(OutOfRange(TomlDateTimeText(TTomlDateTime(FCurrent)), 'TDateTime'));
  V := FCurrent.AsDateTime;
  Consume;
  Result := True;
end;

function TTomlSerialReader.ReadInstant(out V: TInstant): Boolean;
begin
  V := Default(TInstant);
  if (Current.Kind <> TTomlKind.tkDateTime) or
      (TTomlDateTime(FCurrent).DateTimeKind <>
      TTomlDateTimeKind.dkOffsetDateTime) then
    Exit(Mismatch('an offset date-time'));
  var D := TTomlDateTime(FCurrent);
  if (D.Year < 1677) or (D.Year > 2262) then
    Exit(OutOfRange(TomlDateTimeText(D), 'TInstant'));
  var Message := '';
  try
    V := D.AsInstant;
  except
    on E: ETomlError do
      Message := E.Message;
  end;
  if Message <> '' then
  begin
    V := Default(TInstant);
    Exit(OutOfRange(TomlDateTimeText(D), 'TInstant'));
  end;
  Consume;
  Result := True;
end;

function TTomlSerialReader.ReadNumberText(out Text: string): Boolean;
begin
  Text := '';
  case Current.Kind of
    TTomlKind.tkInteger: Text := IntToStr(TTomlInteger(FCurrent).Value);
    TTomlKind.tkFloat: Text := TomlFloatText(TTomlFloat(FCurrent).Value);
  else
    Exit(Mismatch('a float'));
  end;
  Consume;
  Result := True;
end;

function TTomlSerialReader.PeekObjectKey(const Key: string; out Value: string): Boolean;
begin
  Value := '';
  if Current.Kind <> TTomlKind.tkTable then
    Exit(False);
  var V := TTomlTable(FCurrent).Values[Key];
  if (V = nil) or (V.Kind <> TTomlKind.tkString) then
    Exit(False);
  Value := TTomlString(V).Value;
  Result := True;
end;

procedure TTomlSerialReader.Skip;
begin
  if not FHasCurrent then
    InvalidCall('there is no value to skip here');
  Consume;
end;

procedure TTomlSerialReader.Finish;
begin
  if FHasCurrent or (FDepth > 0) then
    InvalidCall('the value is not read to its end');
  inherited Finish;
end;

function TTomlSerialReader.Format: TSerialFormat;
begin
  Result := TSerialFormat.sfToml;
end;
