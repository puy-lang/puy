constructor TJsonSerialReader.Create(const Reader: TJsonTextReader; const Options: TSerialOptions);
begin
  inherited Create(Options);
  if Reader = nil then
    raise EArgumentException.Create('the reader of a TJsonSerialReader is nil');
  FReader := Reader;
end;

constructor TJsonSerialReader.CreateTokens(const Options: TSerialOptions);
begin
  inherited Create(Options);
end;

// The error that stops the reading for an error of the JSON text: sekSyntax (sekDepth for the
// depth) at the place of the error; the message keeps the reason and the line and column, not
// the path.
function JsonParseError(const E: EJSONParseException): TSerialError;
begin
  var Text := E.Message;
  var PathNote := ' (path ' + E.Path + ')';
  if (E.Path <> '') and
      (Copy(Text, Length(Text) - Length(PathNote) + 1, Length(PathNote)) =
      PathNote) then
    Text := Copy(Text, 1, Length(Text) - Length(PathNote));
  var Kind := TSerialErrorKind.sekSyntax;
  if Pos('maximum nesting depth of ', Text) = 1 then
    Kind := TSerialErrorKind.sekDepth;
  Result := TSerialError.Create(E.Path, Kind, Text);
end;

procedure TJsonSerialReader.ReadToken;
begin
  try
    FReader.Read;
  except
    on E: EJSONParseException do
      Exception.RaiseOuterException(ESerializationError.Create(ErrorsAnd(JsonParseError(E))));
  end;
  FCurrentKind := FReader.TokenType;
  FCurrentText := FReader.Text;
end;

// Reads the next token into FCurrentKind and FCurrentText.
procedure TJsonSerialReader.Fetch;
begin
  if FFirst = FLast then
  begin
    ReadToken;
    Exit;
  end;
  FCurrentKind := FPending[FFirst].Kind;
  FCurrentText := FPending[FFirst].Text;
  FPending[FFirst] := Default(TToken);
  Inc(FFirst);
  if FFirst = FLast then
  begin
    FFirst := 0;
    FLast := 0;
  end;
end;

// The N-th token after the current one (N >= 1).
function TJsonSerialReader.Ahead(N: Integer): TToken;
begin
  var Kind := CurrentKind;
  var Text := FCurrentText;
  while FLast - FFirst < N do
  begin
    if FLast = Length(FPending) then
      SetLength(FPending, FLast * 2 + 8);
    ReadToken;
    FPending[FLast].Kind := FCurrentKind;
    FPending[FLast].Text := FCurrentText;
    Inc(FLast);
  end;
  FCurrentKind := Kind;
  FCurrentText := Text;
  Result := FPending[FFirst + N - 1];
end;

// The kind of the next token, read into FCurrent when it is not yet.
function TJsonSerialReader.CurrentKind: TJsonToken;
begin
  if not FHasCurrent then
  begin
    Fetch;
    FHasCurrent := True;
  end;
  Result := FCurrentKind;
end;

procedure TJsonSerialReader.Consume;
begin
  FHasCurrent := False;
end;

procedure TJsonSerialReader.InvalidCall(const Reason: string);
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

// The kind of the next value as the errors name it.
function TJsonSerialReader.Found: string;
begin
  case CurrentKind of
    TJsonToken.StartObject: Result := 'an object';
    TJsonToken.StartArray: Result := 'an array';
    TJsonToken.&String: Result := 'a string';
    TJsonToken.Integer, TJsonToken.Float: Result := 'a number';
    TJsonToken.Boolean: Result := 'a boolean';
    TJsonToken.Null: Result := 'null';
  else
    begin
      InvalidCall('there is no value to read here');
      Result := '';
    end;
  end;
end;

// Records that the next value is not the one expected, skips it and returns False.
function TJsonSerialReader.Mismatch(const Expected: string): Boolean;
begin
  AddError(TSerialErrorKind.sekTypeMismatch, Path, 'expected ' + Expected + ' but found ' + Found);
  Skip;
  Result := False;
end;

// Records that the number Text is out of the range of TypeName, skips it and returns False.
function TJsonSerialReader.OutOfRange(const Text, TypeName: string): Boolean;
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

// Records the invalid value of the next value, skips it and returns False.
function TJsonSerialReader.Invalid(const Message: string): Boolean;
begin
  AddError(TSerialErrorKind.sekInvalidValue, Path, Message);
  Skip;
  Result := False;
end;

function TJsonSerialReader.Peek: TSerialKind;
begin
  case CurrentKind of
    TJsonToken.StartObject: Result := TSerialKind.skObject;
    TJsonToken.StartArray: Result := TSerialKind.skArray;
    TJsonToken.&String: Result := TSerialKind.skString;
    TJsonToken.Integer, TJsonToken.Float: Result := TSerialKind.skNumber;
    TJsonToken.Boolean: Result := TSerialKind.skBoolean;
    TJsonToken.Null: Result := TSerialKind.skNull;
  else
    begin
      InvalidCall('there is no value to read here');
      Result := TSerialKind.skNull;
    end;
  end;
end;

function TJsonSerialReader.BeginObject: Boolean;
begin
  if CurrentKind <> TJsonToken.StartObject then
    Exit(Mismatch('an object'));
  Consume;
  Entered(True);
  Result := True;
end;

function TJsonSerialReader.NextName(out Name: string): Boolean;
begin
  Name := '';
  if not InObject then
    InvalidCall('a key is read only in an object');
  case CurrentKind of
    TJsonToken.PropertyName:
    begin
      Name := FCurrentText;
      Consume;
      Named(Name);
      Result := True;
    end;
    TJsonToken.EndObject:
    begin
      Consume;
      Left;
      Result := False;
    end;
  else
    begin
      InvalidCall('a key or the end of an object is expected');
      Result := False;
    end;
  end;
end;

function TJsonSerialReader.BeginArray: Boolean;
begin
  if CurrentKind <> TJsonToken.StartArray then
    Exit(Mismatch('an array'));
  Consume;
  Entered(False);
  Result := True;
end;

function TJsonSerialReader.NextElement: Boolean;
begin
  if not InArray then
    InvalidCall('an element is read only in an array');
  case CurrentKind of
    TJsonToken.EndArray:
    begin
      Consume;
      Left;
      Result := False;
    end;
    TJsonToken.PropertyName, TJsonToken.EndObject, TJsonToken.None:
    begin
      InvalidCall('an element or the end of an array is expected');
      Result := False;
    end;
  else
    begin
      NextIndex;
      Result := True;
    end;
  end;
end;

function TJsonSerialReader.TryReadNull: Boolean;
begin
  Result := CurrentKind = TJsonToken.Null;
  if Result then
    Consume;
end;

function TJsonSerialReader.ReadBoolean(out V: Boolean): Boolean;
begin
  V := False;
  if CurrentKind <> TJsonToken.Boolean then
    Exit(Mismatch('a boolean'));
  V := FCurrentText = 'true';
  Consume;
  Result := True;
end;

function TJsonSerialReader.ReadInt64(out V: Int64): Boolean;
begin
  V := 0;
  CurrentKind;
  var Text := FCurrentText;
  // The text of an Integer token has the form of a JSON integer; one of at most 18 characters
  // fits in Int64
  if (FCurrentKind = TJsonToken.Integer) and (Length(Text) <= 18) then
  begin
    V := StrToInt64(Text);
    Consume;
    Exit(True);
  end;
  case FCurrentKind of
    TJsonToken.Integer: ;
    TJsonToken.Float:
    begin
      AddError(
        TSerialErrorKind.sekTypeMismatch,
        Path,
        'expected an integer but found ' +
            ShownValue(Text)
      );
      Skip;
      Exit(False);
    end;
    TJsonToken.&String:
      if not (Options.LargeIntegersAsString and IsIntegerText(Text)) then
        Exit(Mismatch('an integer'));
  else
    Exit(Mismatch('an integer'));
  end;
  var Negative: Boolean;
  var Magnitude: UInt64;
  if not TryParseInteger(Text, Negative, Magnitude) then
    Exit(OutOfRange(Text, 'Int64'));
  if not Negative and (Magnitude <= UInt64(High(Int64))) then
    V := Int64(Magnitude)
  else if Negative and (Magnitude <= UInt64(High(Int64))) then
    V := -Int64(Magnitude)
  else if Negative and (Magnitude = UInt64(High(Int64)) + 1) then
    V := Low(Int64)
  else
    Exit(OutOfRange(Text, 'Int64'));
  Consume;
  Result := True;
end;

function TJsonSerialReader.ReadUInt64(out V: UInt64): Boolean;
begin
  V := 0;
  CurrentKind;
  var Text := FCurrentText;
  if (FCurrentKind = TJsonToken.Integer) and (Length(Text) <= 18) and (Text[1] <> '-') then
  begin
    V := UInt64(StrToInt64(Text));
    Consume;
    Exit(True);
  end;
  case FCurrentKind of
    TJsonToken.Integer: ;
    TJsonToken.Float:
    begin
      AddError(
        TSerialErrorKind.sekTypeMismatch,
        Path,
        'expected an integer but found ' +
            ShownValue(Text)
      );
      Skip;
      Exit(False);
    end;
    TJsonToken.&String:
      if not (Options.LargeIntegersAsString and IsIntegerText(Text)) then
        Exit(Mismatch('an integer'));
  else
    Exit(Mismatch('an integer'));
  end;
  var Negative: Boolean;
  var Magnitude: UInt64;
  if not TryParseInteger(Text, Negative, Magnitude) or (Negative and (Magnitude <> 0)) then
    Exit(OutOfRange(Text, 'UInt64'));
  V := Magnitude;
  Consume;
  Result := True;
end;

// The next value as a Double: a number, or with FloatSpecials the strings NaN, Infinity and
// -Infinity, not consumed yet. False (after recording the error and skipping) when it is not
// one or overflows.
function TJsonSerialReader.TryReadReal(out V: Double): Boolean;
begin
  V := 0;
  CurrentKind;
  var Text := FCurrentText;
  case FCurrentKind of
    TJsonToken.Integer, TJsonToken.Float:
    begin
      V := StrToFloat(Text);
      if IsInfinite(V) then
      begin
        V := 0;
        Exit(OutOfRange(Text, 'Double'));
      end;
    end;
    TJsonToken.&String:
      if Options.FloatSpecials and (Text = 'NaN') then
        V := NaN
      else if Options.FloatSpecials and (Text = 'Infinity') then
        V := Infinity
      else if Options.FloatSpecials and (Text = '-Infinity') then
        V := NegInfinity
      else
        Exit(Mismatch('a number'));
  else
    Exit(Mismatch('a number'));
  end;
  Result := True;
end;

function TJsonSerialReader.ReadDouble(out V: Double): Boolean;
begin
  Result := TryReadReal(V);
  if Result then
    Consume;
end;

function TJsonSerialReader.ReadSingle(out V: Single): Boolean;
begin
  V := 0;
  var D: Double;
  if not TryReadReal(D) then
    Exit(False);
  var S: Single := D;
  if IsInfinite(S) and not IsInfinite(D) then
    Exit(OutOfRange(FCurrentText, 'Single'));
  V := S;
  Consume;
  Result := True;
end;

// The Currency of the JSON number Text when it has at most four decimals and is in the range,
// from the decimal digits (not through a Double).
function JsonTryCurrency(const Text: string; out V: Currency): Boolean;
begin
  V := 0;
  var I := 1;
  var Negative := Text[1] = '-';
  if Negative then
    Inc(I);
  // The digits of the integer and fraction parts (taken with one Copy each, so that a long
  // number takes time in proportion to its length), and the decimals among them
  var Start := I;
  while (I <= Length(Text)) and (Text[I] >= '0') and (Text[I] <= '9') do
    Inc(I);
  var Digits := Copy(Text, Start, I - Start);
  var Decimals := 0;
  if (I <= Length(Text)) and (Text[I] = '.') then
  begin
    Inc(I);
    Start := I;
    while (I <= Length(Text)) and (Text[I] >= '0') and (Text[I] <= '9') do
      Inc(I);
    Decimals := I - Start;
    Digits := Digits + Copy(Text, Start, Decimals);
  end;
  // The exponent, capped where any nonzero value is out of range either way
  var Exponent := 0;
  if I <= Length(Text) then
  begin
    Inc(I);
    var ExponentNegative := Text[I] = '-';
    if (Text[I] = '-') or (Text[I] = '+') then
      Inc(I);
    while I <= Length(Text) do
    begin
      if Exponent < 100000000 then
        Exponent := Exponent * 10 + Ord(Text[I]) - Ord('0');
      Inc(I);
    end;
    if ExponentNegative then
      Exponent := -Exponent;
  end;
  var First := 1;
  while (First <= Length(Digits)) and (Digits[First] = '0') do
    Inc(First);
  Digits := Copy(Digits, First, Length(Digits) - First + 1);
  if Digits = '' then
    Exit(True);
  // The value in units of 1/10000 is Digits * 10^Shift
  var Shift := Int64(4) - Decimals + Exponent;
  if Shift < 0 then
  begin
    if -Shift >= Length(Digits) then
      Exit(False);
    for var J := Length(Digits) + Shift + 1 to Length(Digits) do
      if Digits[J] <> '0' then
        Exit(False);
    Digits := Copy(Digits, 1, Length(Digits) + Shift);
  end
  else if Length(Digits) + Shift > 19 then
    Exit(False)
  else
    Digits := Digits + StringOfChar('0', Shift);
  var Units: UInt64 := 0;
  for var Digit in Digits do
  begin
    var D := UInt64(Ord(Digit) - Ord('0'));
    if Units > (High(UInt64) - D) div 10 then
      Exit(False);
    Units := Units * 10 + D;
  end;
  var Limit := UInt64(High(Int64));
  if Negative then
    Limit := Limit + 1;
  if Units > Limit then
    Exit(False);
  var Whole: Int64 := Int64(Units div 10000);
  var Part: Int64 := Int64(Units mod 10000);
  // Built with its sign, as the lowest value has no positive counterpart
  if Negative then
  begin
    Whole := -Whole;
    Part := -Part;
  end;
  V := Whole;
  V := V + Currency(Part) / 10000;
  Result := True;
end;

function TJsonSerialReader.ReadCurrency(out V: Currency): Boolean;
begin
  V := 0;
  if not (CurrentKind in [TJsonToken.Integer, TJsonToken.Float]) then
    Exit(Mismatch('a number'));
  if not JsonTryCurrency(FCurrentText, V) then
  begin
    AddError(
      TSerialErrorKind.sekOutOfRange,
      Path,
      ShownValue(FCurrentText) +
          ' cannot be represented as `Currency`'
    );
    Skip;
    Exit(False);
  end;
  Consume;
  Result := True;
end;

function TJsonSerialReader.ReadString(out V: string): Boolean;
begin
  V := '';
  if CurrentKind <> TJsonToken.&String then
    Exit(Mismatch('a string'));
  V := FCurrentText;
  Consume;
  Result := True;
end;

function TJsonSerialReader.ReadBytes(out V: TBytes): Boolean;
begin
  V := nil;
  if CurrentKind <> TJsonToken.&String then
    Exit(Mismatch('a string'));
  var Message := '';
  try
    V := TNetEncoding.Base64.DecodeStringToBytes(FCurrentText);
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

function TJsonSerialReader.ReadDateTime(out V: TDateTime): Boolean;
begin
  V := 0;
  if CurrentKind <> TJsonToken.&String then
    Exit(Mismatch('a string'));
  if not TSerialRules.TryStringToDateTime(FCurrentText, V) then
  begin
    V := 0;
    Exit(Invalid('''' + ShownValue(FCurrentText) + ''' is not a valid date and time'));
  end;
  Consume;
  Result := True;
end;

function TJsonSerialReader.ReadInstant(out V: TInstant): Boolean;
begin
  V := Default(TInstant);
  if CurrentKind <> TJsonToken.&String then
    Exit(Mismatch('a string'));
  if not TInstant.TryParse(FCurrentText, V) then
  begin
    V := Default(TInstant);
    Exit(Invalid('''' + ShownValue(FCurrentText) + ''' is not a valid RFC 3339 date and time'));
  end;
  Consume;
  Result := True;
end;

function TJsonSerialReader.ReadNumberText(out Text: string): Boolean;
begin
  Text := '';
  if not (CurrentKind in [TJsonToken.Integer, TJsonToken.Float]) then
    Exit(Mismatch('a number'));
  Text := FCurrentText;
  Consume;
  Result := True;
end;

function TJsonSerialReader.PeekObjectKey(const Key: string; out Value: string): Boolean;
begin
  Value := '';
  if CurrentKind <> TJsonToken.StartObject then
    Exit(False);
  Result := False;
  var Depth := 1;
  var N := 1;
  while True do
  begin
    var Token := Ahead(N);
    case Token.Kind of
      TJsonToken.StartObject, TJsonToken.StartArray:
        Inc(Depth);
      TJsonToken.EndObject, TJsonToken.EndArray:
      begin
        Dec(Depth);
        if Depth = 0 then
          Exit(False);
      end;
      TJsonToken.PropertyName:
        if (Depth = 1) and (Token.Text = Key) then
        begin
          var Next := Ahead(N + 1);
          if Next.Kind <> TJsonToken.&String then
            Exit(False);
          Value := Next.Text;
          Exit(True);
        end;
    end;
    Inc(N);
  end;
end;

procedure TJsonSerialReader.Skip;
begin
  case CurrentKind of
    TJsonToken.StartObject, TJsonToken.StartArray:
    begin
      Consume;
      var Depth := 1;
      while Depth > 0 do
      begin
        Fetch;
        case FCurrentKind of
          TJsonToken.StartObject, TJsonToken.StartArray: Inc(Depth);
          TJsonToken.EndObject, TJsonToken.EndArray: Dec(Depth);
        end;
      end;
    end;
    TJsonToken.PropertyName, TJsonToken.EndObject, TJsonToken.EndArray, TJsonToken.None:
      InvalidCall('there is no value to skip here');
  else
    Consume;
  end;
end;

procedure TJsonSerialReader.Finish;
begin
  if (FHasCurrent and (FCurrentKind <> TJsonToken.None)) or (FFirst <> FLast) then
    InvalidCall('the value is not read to its end');
  if not FHasCurrent then
  begin
    Fetch;
    if FCurrentKind <> TJsonToken.None then
      InvalidCall('the value is not read to its end');
  end;
  inherited Finish;
end;

function TJsonSerialReader.Format: TSerialFormat;
begin
  Result := TSerialFormat.sfJson;
end;
