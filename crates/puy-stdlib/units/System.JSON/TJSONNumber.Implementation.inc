constructor TJSONNumber.CreateToken(const Text: string);
begin
  inherited Create;
  FText := Text;
end;

constructor TJSONNumber.Create(Value: Integer);
begin
  inherited Create;
  FText := IntToStr(Int64(Value));
end;

constructor TJSONNumber.Create(Value: Int64);
begin
  inherited Create;
  FText := IntToStr(Value);
end;

constructor TJSONNumber.Create(Value: UInt64);
begin
  inherited Create;
  FText := IntToStr(Value);
end;

constructor TJSONNumber.Create(Value: Double);
begin
  inherited Create;
  var Writer := TJsonTextWriter.Create;
  Writer.WriteValue(Value);
  FText := Writer.ToString;
end;

constructor TJSONNumber.Create(Value: Currency);
begin
  inherited Create;
  var Writer := TJsonTextWriter.Create;
  Writer.WriteValue(Value);
  FText := Writer.ToString;
end;

constructor TJSONNumber.Create(const Text: string);
begin
  inherited Create;
  var Syntax := Default(TJsonNumberSyntax);
  for var C in Text do
    if not Syntax.Scan(Ord(C)) then
      raise EJSONException.Create('''' + Text + ''' is not a valid JSON number');
  if Syntax.Token = TJsonToken.None then
    raise EJSONException.Create('''' + Text + ''' is not a valid JSON number');
  FText := Text;
end;

function TJSONNumber.GetText: string;
begin
  Result := FText;
end;

function TJSONNumber.GetIsInteger: Boolean;
begin
  for var C in FText do
    if (C = '.') or (C = 'e') or (C = 'E') then
      Exit(False);
  Result := True;
end;

procedure TJSONNumber.RequireInteger;
begin
  if not IsInteger then
    raise EJSONException.Create('JSON number ' + FText + ' is not an integer');
end;

function JsonNumberRangeError(const Text, TargetName: string): EJSONException;
begin
  Result := EJSONException.Create(
    'JSON number ' + Text + ' is out of range for `' +
        TargetName + '`'
  );
end;

function TJSONNumber.ReadInt64(const TargetName: string; MinValue, MaxValue: Int64): Int64;
begin
  RequireInteger;
  if not Int64.TryParse(FText, Result) or (Result < MinValue) or (Result > MaxValue) then
    raise JsonNumberRangeError(FText, TargetName);
end;

function TJSONNumber.GetAsInt: Integer;
begin
  Result := Integer(ReadInt64('Integer', Low(Integer), High(Integer)));
end;

function TJSONNumber.GetAsInt64: Int64;
begin
  Result := ReadInt64('Int64', Low(Int64), High(Int64));
end;

function TJSONNumber.GetAsUInt64: UInt64;
begin
  RequireInteger;
  if not UInt64.TryParse(FText, Result) then
    raise JsonNumberRangeError(FText, 'UInt64');
end;

function TJSONNumber.ReadDouble(const TargetName: string): Double;
begin
  Result := StrToFloat(FText);
  if IsInfinite(Result) then
    raise JsonNumberRangeError(FText, TargetName);
end;

function TJSONNumber.GetAsDouble: Double;
begin
  Result := ReadDouble('Double');
end;

function JsonCurrencyError(const Text: string): EJSONException;
begin
  Result := EJSONException.Create('JSON number ' + Text + ' cannot be represented as `Currency`');
end;

function TJSONNumber.GetAsCurrency: Currency;
const
  Scale = 10000;
  SmallestUnit: Currency = 0.0001;
begin
  var Negative := FText[1] = '-';
  var I := 1 + Ord(Negative);
  var Length := System.Length(FText);
  var First := 0;
  var Last := 0;
  var FractionDigits := 0;
  var TrailingZeros := 0;
  var InFraction := False;
  // Keep only the significant digits. Trailing zeros shift the decimal scale without rounding.
  while I <= Length do
  begin
    var C := FText[I];
    if (C = 'e') or (C = 'E') then
      Break;
    if C = '.' then
      InFraction := True
    else
    begin
      if InFraction then
        Inc(FractionDigits);
      if C <> '0' then
      begin
        if First = 0 then
          First := I;
        Last := I;
        TrailingZeros := 0;
      end
      else
        Inc(TrailingZeros);
    end;
    Inc(I);
  end;
  if First = 0 then
    Exit(0);

  var Exponent: Int64 := 0;
  if I <= Length then
  begin
    Inc(I);
    var ExponentNegative := FText[I] = '-';
    if ExponentNegative or (FText[I] = '+') then
      Inc(I);
    for var J := I to Length do
    begin
      Exponent := 10 * Exponent + Ord(FText[J]) - Ord('0');
      // Even the entire mantissa cannot compensate for an exponent this large.
      if Exponent > Int64(Length) + 19 then
        raise JsonCurrencyError(FText);
    end;
    if ExponentNegative then
      Exponent := -Exponent;
  end;

  var Shift := Exponent - FractionDigits + TrailingZeros + 4;
  if (Shift < 0) or (Shift > 18) then
    raise JsonCurrencyError(FText);

  var Limit := UInt64(High(Int64)) + UInt64(Ord(Negative));
  var Magnitude: UInt64 := 0;
  for var J := First to Last do
    if FText[J] <> '.' then
    begin
      var Digit := UInt64(Ord(FText[J]) - Ord('0'));
      if Magnitude > (Limit - Digit) div 10 then
        raise JsonCurrencyError(FText);
      Magnitude := Magnitude * 10 + Digit;
    end;
  for var J := 1 to Shift do
  begin
    if Magnitude > Limit div 10 then
      raise JsonCurrencyError(FText);
    Magnitude := Magnitude * 10;
  end;

  // Convert the whole and fractional parts separately to avoid an intermediate float.
  var Whole := Int64(Magnitude div Scale);
  var Fraction := Int64(Magnitude mod Scale);
  if Negative then
  begin
    Whole := -Whole;
    Fraction := -Fraction;
  end;
  Result := Currency(Whole) + Currency(Fraction) * SmallestUnit;
end;
