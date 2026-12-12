{ TCsvSerialReader }

constructor TCsvSerialReader.Create(
  const Reader: TCsvReader;
  const Names: TArray<string>;
  const Options: TSerialOptions
);
begin
  inherited Create(Options);
  if Reader = nil then
    raise EArgumentNilException.Create('the reader of a TCsvSerialReader is nil');
  FReader := Reader;
  FNames := Names;
  FState := TCsvSerialReaderState.csrDone;
end;

constructor TCsvSerialReader.CreateEmpty(const Options: TSerialOptions);
begin
  inherited Create(Options);
  FState := TCsvSerialReaderState.csrTop;
end;

function TCsvSerialReader.NextRow: Boolean;
begin
  if FReader = nil then
    Exit(False);
  if not FStarted then
  begin
    // The rows are the elements of an array: the place of a member is /<row>/<key>
    Entered(False);
    FStarted := True;
  end;
  if not FReader.ReadRecord(FFields) then
  begin
    Left;
    FState := TCsvSerialReaderState.csrDone;
    FReader := nil;
    Exit(False);
  end;
  if Length(FFields) <> Length(FNames) then
    raise ECsvParseError.Create(
      'expected ' + IntToStr(Length(FNames)) + ' fields but found ' +
          IntToStr(Length(FFields)),
      FReader.Line,
      1
    );
  FQuoted := FReader.FQuoted;
  NextIndex;
  FState := TCsvSerialReaderState.csrTop;
  Result := True;
end;

procedure TCsvSerialReader.Invalid(const Call: string);
begin
  raise ESerializationError.Create(
    [
      TSerialError.Create(
        Path,
        TSerialErrorKind.sekInvalidValue,
        'invalid reader call: ' + Call
      )
    ]
  );
end;

function TCsvSerialReader.Bad(Kind: TSerialErrorKind; const At, Message: string): Boolean;
begin
  AddError(Kind, At, Message);
  Result := False;
end;

function TCsvSerialReader.Consume: Boolean;
begin
  FTaken := '';
  case FState of
    TCsvSerialReaderState.csrValue:
    begin
      FTaken := FFields[FCol];
      Inc(FCol);
      FState := TCsvSerialReaderState.csrKey;
      Result := True;
    end;
    TCsvSerialReaderState.csrTop:
    begin
      // A row is an object: a value of another type is not read from it
      var At := Path;
      FState := TCsvSerialReaderState.csrDone;
      Result := Bad(
        TSerialErrorKind.sekTypeMismatch,
        At,
        'expected an object but found a CSV row'
      );
    end;
  else
    Invalid('a value outside a row');
    Result := False;
  end;
end;

function TCsvSerialReader.Text(out S: string): Boolean;
begin
  Result := Consume;
  S := FTaken;
end;

function TCsvSerialReader.Peek: TSerialKind;
begin
  case FState of
    TCsvSerialReaderState.csrTop: Result := TSerialKind.skObject;
    TCsvSerialReaderState.csrValue: Result := TSerialKind.skString;
  else
    Invalid('Peek');
    Result := TSerialKind.skNull;
  end;
end;

function TCsvSerialReader.BeginObject: Boolean;
begin
  if FState = TCsvSerialReaderState.csrTop then
  begin
    Entered(True);
    FCol := 0;
    FState := TCsvSerialReaderState.csrKey;
    Exit(True);
  end;
  // A field holds no object (the Shapes of CSV keep this from the generated code)
  var At := Path;
  if not Consume then
    Exit(False);
  Result := Bad(TSerialErrorKind.sekTypeMismatch, At, 'expected an object but found a string');
end;

function TCsvSerialReader.NextName(out Name: string): Boolean;
begin
  Name := '';
  if FState <> TCsvSerialReaderState.csrKey then
    Invalid('NextName');
  // A field left unquoted and empty is not a key
  while (FCol < Length(FFields)) and (FFields[FCol] = '') and not FQuoted[FCol] do
    Inc(FCol);
  if FCol >= Length(FFields) then
  begin
    Left;
    FState := TCsvSerialReaderState.csrDone;
    Exit(False);
  end;
  Name := FNames[FCol];
  Named(Name);
  FState := TCsvSerialReaderState.csrValue;
  Result := True;
end;

function TCsvSerialReader.BeginArray: Boolean;
begin
  var At := Path;
  if not Consume then
    Exit(False);
  Result := Bad(TSerialErrorKind.sekTypeMismatch, At, 'expected an array but found a string');
end;

function TCsvSerialReader.NextElement: Boolean;
begin
  Invalid('NextElement');
  Result := False;
end;

function TCsvSerialReader.TryReadNull: Boolean;
begin
  // An empty unquoted field is not a key, so a value is never null
  Result := False;
end;

function TCsvSerialReader.ReadBoolean(out V: Boolean): Boolean;
begin
  V := False;
  var S: string;
  if not Text(S) then
    Exit(False);
  if SameText(S, 'true') then
    V := True
  else if not SameText(S, 'false') then
    Exit(
      Bad(
        TSerialErrorKind.sekTypeMismatch,
        Path,
        'expected true or false but found ''' +
            ShownValue(S) + ''''
      )
    );
  Result := True;
end;

function TCsvSerialReader.ReadInt64(out V: Int64): Boolean;
begin
  V := 0;
  var S: string;
  if not Text(S) then
    Exit(False);
  var Negative: Boolean;
  var Magnitude: UInt64;
  if not TryParseInteger(S, Negative, Magnitude) then
  begin
    if IsIntegerText(S) then
      Exit(
        Bad(
          TSerialErrorKind.sekOutOfRange,
          Path,
          ShownValue(S) +
              ' is out of range for `Int64`'
        )
      );
    Exit(
      Bad(
        TSerialErrorKind.sekTypeMismatch,
        Path,
        'expected an integer but found ''' +
            ShownValue(S) + ''''
      )
    );
  end;
  if Negative then
  begin
    if Magnitude > UInt64(9223372036854775808) then
      Exit(
        Bad(
          TSerialErrorKind.sekOutOfRange,
          Path,
          ShownValue(S) +
              ' is out of range for `Int64`'
        )
      );
    // 2^63 is the only magnitude that does not fit Int64 (Low(Int64))
    if Magnitude = UInt64(9223372036854775808) then
      V := Low(Int64)
    else
      V := -Int64(Magnitude);
  end
  else if Magnitude > UInt64(High(Int64)) then
    Exit(
      Bad(
        TSerialErrorKind.sekOutOfRange,
        Path,
        ShownValue(S) +
            ' is out of range for `Int64`'
      )
    )
  else
    V := Int64(Magnitude);
  Result := True;
end;

function TCsvSerialReader.ReadUInt64(out V: UInt64): Boolean;
begin
  V := 0;
  var S: string;
  if not Text(S) then
    Exit(False);
  var Negative: Boolean;
  var Magnitude: UInt64;
  if not TryParseInteger(S, Negative, Magnitude) then
  begin
    if IsIntegerText(S) then
      Exit(
        Bad(
          TSerialErrorKind.sekOutOfRange,
          Path,
          ShownValue(S) +
              ' is out of range for `UInt64`'
        )
      );
    Exit(
      Bad(
        TSerialErrorKind.sekTypeMismatch,
        Path,
        'expected an integer but found ''' +
            ShownValue(S) + ''''
      )
    );
  end;
  if Negative and (Magnitude <> 0) then
    Exit(
      Bad(
        TSerialErrorKind.sekOutOfRange,
        Path,
        ShownValue(S) +
            ' is out of range for `UInt64`'
      )
    );
  V := Magnitude;
  Result := True;
end;

function TCsvSerialReader.TryReadReal(const TypeName: string; out V: Double): Boolean;
begin
  V := 0;
  var S: string;
  if not Text(S) then
    Exit(False);
  if Options.FloatSpecials then
  begin
    if S = 'NaN' then
    begin
      V := NaN;
      Exit(True);
    end;
    if S = 'Infinity' then
    begin
      V := Infinity;
      Exit(True);
    end;
    if S = '-Infinity' then
    begin
      V := NegInfinity;
      Exit(True);
    end;
  end;
  if not IsNumberText(S) then
    Exit(
      Bad(
        TSerialErrorKind.sekTypeMismatch,
        Path,
        'expected a number but found ''' +
            ShownValue(S) + ''''
      )
    );
  V := StrToFloat(S);
  if IsInfinite(V) or ((TypeName = 'Single') and (Abs(V) > MaxSingle)) then
  begin
    V := 0;
    Exit(
      Bad(
        TSerialErrorKind.sekOutOfRange,
        Path,
        ShownValue(S) +
            ' is out of range for `' + TypeName + '`'
      )
    );
  end;
  Result := True;
end;

function TCsvSerialReader.ReadDouble(out V: Double): Boolean;
begin
  Result := TryReadReal('Double', V);
end;

function TCsvSerialReader.ReadSingle(out V: Single): Boolean;
begin
  var D: Double;
  Result := TryReadReal('Single', D);
  V := D;
end;

function TCsvSerialReader.ReadCurrency(out V: Currency): Boolean;
begin
  V := 0;
  var S: string;
  if not Text(S) then
    Exit(False);
  if not IsNumberText(S) then
    Exit(
      Bad(
        TSerialErrorKind.sekTypeMismatch,
        Path,
        'expected a number but found ''' +
            ShownValue(S) + ''''
      )
    );
  if not TryParseCurrency(S, V) then
    Exit(
      Bad(
        TSerialErrorKind.sekOutOfRange,
        Path,
        ShownValue(S) +
            ' cannot be represented as `Currency`'
      )
    );
  Result := True;
end;

function TCsvSerialReader.ReadString(out V: string): Boolean;
begin
  Result := Text(V);
end;

function TCsvSerialReader.ReadBytes(out V: TBytes): Boolean;
begin
  V := nil;
  var S: string;
  if not Text(S) then
    Exit(False);
  var Message := '';
  try
    V := TNetEncoding.Base64.DecodeStringToBytes(S);
  except
    on E: EEncodingError do
      Message := 'invalid Base64: ' + E.Message;
  end;
  if Message <> '' then
  begin
    V := nil;
    Exit(Bad(TSerialErrorKind.sekInvalidValue, Path, Message));
  end;
  Result := True;
end;

function TCsvSerialReader.ReadDateTime(out V: TDateTime): Boolean;
begin
  V := 0;
  var S: string;
  if not Text(S) then
    Exit(False);
  if not TSerialRules.TryStringToDateTime(S, V) then
  begin
    V := 0;
    Exit(
      Bad(
        TSerialErrorKind.sekInvalidValue,
        Path,
        '''' + ShownValue(S) +
            ''' is not a valid date and time'
      )
    );
  end;
  Result := True;
end;

function TCsvSerialReader.ReadInstant(out V: TInstant): Boolean;
begin
  V := System.Default(TInstant);
  var S: string;
  if not Text(S) then
    Exit(False);
  if not TInstant.TryParse(S, V) then
  begin
    V := System.Default(TInstant);
    Exit(
      Bad(
        TSerialErrorKind.sekInvalidValue,
        Path,
        '''' + ShownValue(S) +
            ''' is not a valid RFC 3339 date and time'
      )
    );
  end;
  Result := True;
end;

function TCsvSerialReader.ReadNumberText(out Text: string): Boolean;
begin
  if not Self.Text(Text) then
    Exit(False);
  if not IsNumberText(Text) then
  begin
    Result := Bad(
      TSerialErrorKind.sekTypeMismatch,
      Path,
      'expected a number but found ''' +
          ShownValue(Text) + ''''
    );
    Text := '';
    Exit;
  end;
  Result := True;
end;

function TCsvSerialReader.PeekObjectKey(const Key: string; out Value: string): Boolean;
begin
  Value := '';
  if FState <> TCsvSerialReaderState.csrTop then
    Exit(False);
  for var I := 0 to High(FNames) do
    if FNames[I] = Key then
    begin
      if (I > High(FFields)) or ((FFields[I] = '') and not FQuoted[I]) then
        Exit(False);
      Value := FFields[I];
      Exit(True);
    end;
  Result := False;
end;

procedure TCsvSerialReader.Skip;
begin
  case FState of
    TCsvSerialReaderState.csrTop: FState := TCsvSerialReaderState.csrDone;
    TCsvSerialReaderState.csrValue:
    begin
      Inc(FCol);
      FState := TCsvSerialReaderState.csrKey;
    end;
  else
    Invalid('Skip');
  end;
end;

function TCsvSerialReader.Format: TSerialFormat;
begin
  Result := TSerialFormat.sfCsv;
end;

{ TCsvSerialWriter }

constructor TCsvSerialWriter.Create(const Options: TSerialOptions);
begin
  inherited Create(Options);
  // The rows are the elements of an array: the place of a member is /<row>/<key>
  Opened(False);
end;

constructor TCsvSerialWriter.Create(
  const Options: TSerialOptions;
  const Columns: TArray<string>
);
begin
  inherited Create(Options);
  FColumns := Copy(Columns);
  // The rows are the elements of an array: the place of a member is /<row>/<key>
  Opened(False);
end;

procedure TCsvSerialWriter.Top(const What: string);
begin
  Fail(
    TSerialErrorKind.sekInvalidValue,
    'a CSV row is written from a record or a class, ' +
        'not ' + What
  );
end;

procedure TCsvSerialWriter.BeginObject(const TypeName: string);
begin
  if FInRow then
    Fail(TSerialErrorKind.sekInvalidValue, 'CSV cannot hold a nested object');
  CheckDepth;
  Opened(True);
  FInRow := True;
  FNext := 0;
  FFields := nil;
  FSet := nil;
  SetLength(FFields, Length(FColumns));
  SetLength(FSet, Length(FColumns));
end;

procedure TCsvSerialWriter.WriteName(const Name: string);
begin
  if not FInRow then
    Fail(TSerialErrorKind.sekInvalidValue, 'invalid writer call: WriteName outside a row');
  FKey := Name;
  Named(Name);
end;

procedure TCsvSerialWriter.EndObject;
begin
  if not FInRow then
    Fail(TSerialErrorKind.sekInvalidValue, 'invalid writer call: EndObject outside a row');
  if FRowCount = Length(FRows) then
  begin
    SetLength(FRows, FRowCount * 2 + 4);
    SetLength(FPresent, FRowCount * 2 + 4);
  end;
  FRows[FRowCount] := FFields;
  FPresent[FRowCount] := FSet;
  Inc(FRowCount);
  FFields := nil;
  FSet := nil;
  FInRow := False;
  Closed;
end;

procedure TCsvSerialWriter.BeginArray(Count: Int64);
begin
  if not FInRow then
    Top('an array');
  Fail(TSerialErrorKind.sekInvalidValue, 'CSV cannot hold an array');
end;

procedure TCsvSerialWriter.EndArray;
begin
  Fail(TSerialErrorKind.sekInvalidValue, 'invalid writer call: EndArray');
end;

procedure TCsvSerialWriter.Value(const S: string; Present: Boolean);
begin
  if not FInRow then
    Top('a single value');
  var I := -1;
  if (FNext < Length(FColumns)) and (FColumns[FNext] = FKey) then
    I := FNext
  else
    for var J := 0 to High(FColumns) do
      if FColumns[J] = FKey then
      begin
        I := J;
        Break;
      end;
  if I < 0 then
  begin
    I := Length(FColumns);
    FColumns := FColumns + [FKey];
  end;
  if I >= Length(FFields) then
  begin
    SetLength(FFields, I + 1);
    SetLength(FSet, I + 1);
  end;
  FFields[I] := S;
  FSet[I] := Present;
  FNext := I + 1;
  Written;
end;

procedure TCsvSerialWriter.WriteNull;
begin
  if not FInRow then
    Top('null');
  Value('', False);
end;

procedure TCsvSerialWriter.WriteBoolean(V: Boolean);
begin
  if V then
    Value('true', True)
  else
    Value('false', True);
end;

procedure TCsvSerialWriter.WriteInt64(V: Int64);
begin
  Value(IntToStr(V), True);
end;

procedure TCsvSerialWriter.WriteUInt64(V: UInt64);
begin
  Value(IntToStr(V), True);
end;

procedure TCsvSerialWriter.WriteDouble(V: Double);
begin
  if IsNan(V) or IsInfinite(V) then
  begin
    var Name := 'NaN';
    if IsInfinite(V) and (V > 0) then
      Name := 'Infinity'
    else if IsInfinite(V) then
      Name := '-Infinity';
    if not Options.FloatSpecials then
      Fail(TSerialErrorKind.sekInvalidValue, Name + ' cannot be written as a CSV number');
    Value(Name, True);
    Exit;
  end;
  Value(FloatToStr(V), True);
end;

procedure TCsvSerialWriter.WriteSingle(V: Single);
begin
  if IsNan(V) or IsInfinite(V) then
    WriteDouble(V)
  else
    Value(FloatToStr(V), True);
end;

procedure TCsvSerialWriter.WriteCurrency(V: Currency);
begin
  Value(TValue.From<Currency>(V).ToString, True);
end;

procedure TCsvSerialWriter.WriteString(const V: string);
begin
  Value(V, True);
end;

procedure TCsvSerialWriter.WriteBytes(const V: TBytes);
begin
  Value(TNetEncoding.Base64.EncodeBytesToString(V), True);
end;

procedure TCsvSerialWriter.WriteDateTime(V: TDateTime);
begin
  Value(DateTimeText(V), True);
end;

procedure TCsvSerialWriter.WriteInstant(V: TInstant);
begin
  Value(V.ToString, True);
end;

procedure TCsvSerialWriter.WriteEnum(const Name: string; Ordinal: Int64);
begin
  Value(Name, True);
end;

function TCsvSerialWriter.Format: TSerialFormat;
begin
  Result := TSerialFormat.sfCsv;
end;

procedure TCsvSerialWriter.WriteTo(const Writer: TCsvWriter; Header: Boolean);
begin
  var N := Length(FColumns);
  if Header then
    Writer.WriteFields(FColumns, []);
  for var R := 0 to FRowCount - 1 do
  begin
    var Fields: TArray<string>;
    var Quote: TArray<Boolean>;
    SetLength(Fields, N);
    SetLength(Quote, N);
    for var I := 0 to High(FRows[R]) do
    begin
      Fields[I] := FRows[R][I];
      // A value whose text is empty is quoted: an empty unquoted field is no value
      Quote[I] := FPresent[R][I] and (Fields[I] = '');
    end;
    Writer.WriteFields(Fields, Quote);
  end;
end;
