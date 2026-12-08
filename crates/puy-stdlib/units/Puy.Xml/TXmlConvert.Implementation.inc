function XmlReal(const S: string; AllowExponent: Boolean): Boolean;
begin
  var I := 1;
  var N := Length(S);
  if (I <= N) and (S[I] in ['+', '-']) then
    Inc(I);
  var Digits := 0;
  while (I <= N) and (S[I] in ['0'..'9']) do
  begin
    Inc(Digits);
    Inc(I);
  end;
  if (I <= N) and (S[I] = '.') then
  begin
    Inc(I);
    while (I <= N) and (S[I] in ['0'..'9']) do
    begin
      Inc(Digits);
      Inc(I);
    end;
  end;
  if Digits = 0 then
    Exit(False);
  if AllowExponent and (I <= N) and (S[I] in ['E', 'e']) then
  begin
    Inc(I);
    if (I <= N) and (S[I] in ['+', '-']) then
      Inc(I);
    var Start := I;
    while (I <= N) and (S[I] in ['0'..'9']) do
      Inc(I);
    if Start = I then
      Exit(False);
  end;
  Result := I > N;
end;

function XmlInteger(const S: string): Boolean;
begin
  var I := 1;
  if (Length(S) > 0) and (S[1] in ['+', '-']) then
    Inc(I);
  if I > Length(S) then
    Exit(False);
  while I <= Length(S) do
  begin
    if not (S[I] in ['0'..'9']) then
      Exit(False);
    Inc(I);
  end;
  Result := True;
end;

function XmlDateType(Info: PTypeInfo): Boolean;
begin
  Result := (Info = System.TypeInfo(TDateTime)) or (Info = System.TypeInfo(TDate)) or
    (Info = System.TypeInfo(TTime));
end;

class function TXmlConvert.ToXmlString(const V: TValue): string;
begin
  if V.TypeInfo = nil then
    Exit('');
  case V.Kind of
    TTypeKind.tkUString, TTypeKind.tkLString: Exit(V.AsString);
    TTypeKind.tkWChar: Exit(Chr(Integer(V.AsOrdinal)));
    TTypeKind.tkInteger, TTypeKind.tkInt64: Exit(V.ToString);
    TTypeKind.tkEnumeration:
      begin
        if V.IsType<Boolean> then
        begin
          if V.AsBoolean then
            Exit('true');
          Exit('false');
        end;
        Exit(V.ToString);
      end;
    TTypeKind.tkFloat:
      begin
        if XmlDateType(V.TypeInfo) then
        begin
          try
            var Date := TDateTime(V.AsExtended);
            Exit(Date.ToString);
          except
            on E: ERangeError do
              raise EXMLDocError.Create('XML date and time is outside years 1 through 9999');
          end;
        end;
        if V.IsType<Currency> then
          Exit(V.ToString);
        var RealValue := V.AsExtended;
        if IsNan(RealValue) then
          Exit('NaN');
        if IsInfinite(RealValue) then
        begin
          if RealValue < 0 then
            Exit('-INF');
          Exit('INF');
        end;
        if V.IsType<Single> then
          Exit(UpperCase(FloatToStr(V.AsType<Single>)));
        Exit(UpperCase(FloatToStr(RealValue)));
      end;
  end;
  raise EXMLDocError.Create('value has no XML lexical representation');
end;

function ConvertXmlString(const S: string; Info: PTypeInfo): TValue;
begin
  if Info = System.TypeInfo(string) then
    Exit(TValue.From<string>(S));
  var Start := 1;
  var Finish := Length(S);
  while (Start <= Finish) and XmlSpace(Ord(S[Start])) do
    Inc(Start);
  while (Finish >= Start) and XmlSpace(Ord(S[Finish])) do
    Dec(Finish);
  var Text := Copy(S, Start, Finish - Start + 1);
  if Info = System.TypeInfo(Boolean) then
  begin
    if (Text = 'true') or (Text = '1') then
      Exit(TValue.From<Boolean>(True));
    if (Text = 'false') or (Text = '0') then
      Exit(TValue.From<Boolean>(False));
  end
  else if XmlDateType(Info) then
  begin
    var Date: TDateTime;
    if TSerialRules.TryStringToDateTime(Text, Date) then
    begin
      if Info = System.TypeInfo(TDate) then
        Exit(TValue.From<TDate>(TDate(Date)));
      if Info = System.TypeInfo(TTime) then
        Exit(TValue.From<TTime>(TTime(Date)));
      Exit(TValue.From<TDateTime>(Date));
    end;
  end
  else if (Info = System.TypeInfo(Double)) or (Info = System.TypeInfo(Single)) then
  begin
    var Number: Double;
    if Text = 'INF' then
      Number := Infinity
    else if Text = '-INF' then
      Number := NegInfinity
    else if Text = 'NaN' then
      Number := NaN
    else if XmlReal(Text, True) then
      Number := StrToFloat(Text)
    else
      Exit(TValue.Empty);
    if Info = System.TypeInfo(Single) then
      Exit(TValue.From<Single>(Single(Number)));
    Exit(TValue.From<Double>(Number));
  end
  else if Info = System.TypeInfo(Currency) then
  begin
    if XmlReal(Text, False) then
    begin
      // Parse at the fixed scale, without rounding through a floating-point number.
      var Point := Pos('.', Text);
      var Whole := Text;
      var Fraction := '';
      if Point > 0 then
      begin
        Whole := Copy(Text, 1, Point - 1);
        Fraction := Copy(Text, Point + 1, Length(Text));
      end;
      if Length(Fraction) > 4 then
      begin
        for var I := 5 to Length(Fraction) do
          if Fraction[I] <> '0' then
            Exit(TValue.Empty);
        Fraction := Copy(Fraction, 1, 4);
      end;
      while Length(Fraction) < 4 do
        Fraction := Fraction + '0';
      var Scaled := StrToInt64(Whole + Fraction);
      var Integral := Currency(Scaled div 10000);
      var Decimal := Currency(Scaled mod 10000) / Currency(10000);
      Exit(TValue.From<Currency>(Integral + Decimal));
    end;
  end
  else if XmlInteger(Text) then
  begin
    if Info = System.TypeInfo(UInt64) then
    begin
      Exit(TValue.From<UInt64>(UInt64.Parse(Text)));
    end
    else
    begin
      Exit(TValue.FromOrdinal(Info, StrToInt64(Text)));
    end;
  end;
  Result := TValue.Empty;
end;

class function TXmlConvert.TryAsType<T>(const V: TValue; out Value: T): Boolean;
begin
  Value := Default(T);
  var Info := System.TypeInfo(T);
  var Kind := TRttiContext.Create.GetType(Info).TypeKind;
  if (Kind <> TTypeKind.tkInteger) and (Kind <> TTypeKind.tkInt64) and
    (Info <> System.TypeInfo(string)) and (Info <> System.TypeInfo(Boolean)) and
    (Info <> System.TypeInfo(Single)) and (Info <> System.TypeInfo(Double)) and
    (Info <> System.TypeInfo(Currency)) and not XmlDateType(Info) then
    Exit(False);
  if V.TryAsType<T>(Value) then
    Exit(True);
  if V.IsEmpty and (Info <> System.TypeInfo(string)) then
    Exit(False);
  try
    var Converted := ConvertXmlString(ToXmlString(V), Info);
    Result := Converted.TryAsType<T>(Value);
  except
    on E: EXMLDocError do Exit(False);
    on E: EConvertError do Exit(False);
    on E: ERangeError do Exit(False);
  end;
end;

class function TXmlConvert.AsType<T>(const V: TValue): T;
begin
  if not TryAsType<T>(V, Result) then
    raise EXMLDocError.Create('value cannot be read as the requested XML type');
end;
