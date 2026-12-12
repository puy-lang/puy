function DotEnvTrimPart(const S: string; First, After: Integer): string;
begin
  while (First < After) and DotEnvSpace(S[First]) do
    Inc(First);
  while (After > First) and DotEnvSpace(S[After - 1]) do
    Dec(After);
  Result := Copy(S, First, After - First);
end;

constructor TDotEnvSerialReader.Create(const Env: TDotEnv; const Options: TSerialOptions);
begin
  inherited Create(Options);
  if Env = nil then
    raise EArgumentNilException.Create('the table of a TDotEnvSerialReader is nil');
  FEnv := Env;
  FKeys := Env.Keys;
  FState := TDotEnvReaderState.dersTop;
end;

procedure TDotEnvSerialReader.Invalid(const Call: string);
begin
  raise ESerializationError.Create(
    ErrorsAnd(
      TSerialError.Create(
        Path,
        TSerialErrorKind.sekInvalidValue,
        'invalid reader call: ' + Call
      )
    )
  );
end;

function TDotEnvSerialReader.Bad(Kind: TSerialErrorKind; const At, Message: string): Boolean;
begin
  AddError(Kind, At, Message);
  Result := False;
end;

function TDotEnvSerialReader.TakeText(out S: string): Boolean;
begin
  S := '';
  if FState = TDotEnvReaderState.dersTop then
  begin
    Skip;
    Exit(Bad(TSerialErrorKind.sekTypeMismatch, '', 'expected an object but found a .env file'));
  end;
  if (FState <> TDotEnvReaderState.dersValue) and (FState <> TDotEnvReaderState.dersElement) then
    Invalid('a value outside a .env member');
  S := FValue;
  Skip;
  Result := True;
end;

function TDotEnvSerialReader.Peek: TSerialKind;
begin
  case FState of
    TDotEnvReaderState.dersTop: Result := TSerialKind.skObject;
    TDotEnvReaderState.dersValue, TDotEnvReaderState.dersElement: Result := TSerialKind.skString;
  else
    Invalid('Peek');
    Result := TSerialKind.skNull;
  end;
end;

function TDotEnvSerialReader.BeginObject: Boolean;
begin
  if FState = TDotEnvReaderState.dersTop then
  begin
    Entered(True);
    FState := TDotEnvReaderState.dersKey;
    Exit(True);
  end;
  var At := Path;
  Skip;
  Result := Bad(TSerialErrorKind.sekTypeMismatch, At, 'expected an object but found a string');
end;

function TDotEnvSerialReader.NextName(out Name: string): Boolean;
begin
  Name := '';
  if FState <> TDotEnvReaderState.dersKey then
    Invalid('NextName');
  if FNextKey = Length(FKeys) then
  begin
    Left;
    FState := TDotEnvReaderState.dersDone;
    Exit(False);
  end;
  Name := FKeys[FNextKey];
  Inc(FNextKey);
  FValue := FEnv[Name];
  Named(Name);
  FState := TDotEnvReaderState.dersValue;
  Result := True;
end;

function TDotEnvSerialReader.BeginArray: Boolean;
begin
  case FState of
    TDotEnvReaderState.dersTop:
    begin
      Skip;
      Exit(Bad(TSerialErrorKind.sekTypeMismatch, '', 'expected an object but found a .env file'));
    end;
    TDotEnvReaderState.dersElement:
    begin
      var At := Path;
      Skip;
      Exit(Bad(TSerialErrorKind.sekTypeMismatch, At, 'a .env value cannot hold a nested array'));
    end;
    TDotEnvReaderState.dersValue:
    begin
      FArrayText := DotEnvTrimPart(FValue, 1, Length(FValue) + 1);
      FValue := '';
      FNextPart := 0;
      if FArrayText <> '' then
        FNextPart := 1;
      Entered(False);
      FState := TDotEnvReaderState.dersArray;
    end;
  else
    Invalid('BeginArray');
  end;
  Result := True;
end;

function TDotEnvSerialReader.NextElement: Boolean;
begin
  if FState <> TDotEnvReaderState.dersArray then
    Invalid('NextElement');
  if FNextPart = 0 then
  begin
    Left;
    FState := TDotEnvReaderState.dersKey;
    FArrayText := '';
    Exit(False);
  end;
  var After := FNextPart;
  var Limit := Length(FArrayText) + 1;
  while (After < Limit) and (FArrayText[After] <> ',') do
    Inc(After);
  FValue := DotEnvTrimPart(FArrayText, FNextPart, After);
  FNextPart := 0;
  if After < Limit then
    FNextPart := After + 1;
  NextIndex;
  FState := TDotEnvReaderState.dersElement;
  Result := True;
end;

function TDotEnvSerialReader.TryReadNull: Boolean;
begin
  Result := False;
end;

function TDotEnvSerialReader.ReadBoolean(out V: Boolean): Boolean;
begin
  V := False;
  var S: string;
  if not TakeText(S) then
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

function TDotEnvSerialReader.ReadInt64(out V: Int64): Boolean;
begin
  V := 0;
  var S: string;
  if not TakeText(S) then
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

function TDotEnvSerialReader.ReadUInt64(out V: UInt64): Boolean;
begin
  V := 0;
  var S: string;
  if not TakeText(S) then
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

function TDotEnvSerialReader.TryReadReal(const TypeName: string; out V: Double): Boolean;
begin
  V := 0;
  var S: string;
  if not TakeText(S) then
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

function TDotEnvSerialReader.ReadDouble(out V: Double): Boolean;
begin
  Result := TryReadReal('Double', V);
end;

function TDotEnvSerialReader.ReadSingle(out V: Single): Boolean;
begin
  var D: Double;
  Result := TryReadReal('Single', D);
  V := D;
end;

function TDotEnvSerialReader.ReadCurrency(out V: Currency): Boolean;
begin
  V := 0;
  var S: string;
  if not TakeText(S) then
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

function TDotEnvSerialReader.ReadString(out V: string): Boolean;
begin
  Result := TakeText(V);
end;

function TDotEnvSerialReader.ReadBytes(out V: TBytes): Boolean;
begin
  V := nil;
  var S: string;
  if not TakeText(S) then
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

function TDotEnvSerialReader.ReadDateTime(out V: TDateTime): Boolean;
begin
  V := 0;
  var S: string;
  if not TakeText(S) then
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

function TDotEnvSerialReader.ReadInstant(out V: TInstant): Boolean;
begin
  V := System.Default(TInstant);
  var S: string;
  if not TakeText(S) then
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

function TDotEnvSerialReader.ReadNumberText(out Text: string): Boolean;
begin
  if not TakeText(Text) then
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

function TDotEnvSerialReader.PeekObjectKey(const Key: string; out Value: string): Boolean;
begin
  Value := '';
  if FState <> TDotEnvReaderState.dersTop then
    Exit(False);
  Result := FEnv.TryGetValue(Key, Value);
end;

procedure TDotEnvSerialReader.Skip;
begin
  case FState of
    TDotEnvReaderState.dersTop: FState := TDotEnvReaderState.dersDone;
    TDotEnvReaderState.dersValue: FState := TDotEnvReaderState.dersKey;
    TDotEnvReaderState.dersElement: FState := TDotEnvReaderState.dersArray;
  else
    Invalid('Skip');
  end;
  FValue := '';
end;

procedure TDotEnvSerialReader.Finish;
begin
  if FState <> TDotEnvReaderState.dersDone then
    Invalid('Finish');
  inherited Finish;
end;

function TDotEnvSerialReader.Format: TSerialFormat;
begin
  Result := TSerialFormat.sfEnv;
end;
