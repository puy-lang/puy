type
  TCborKind = (
    ckUnsigned,
    ckNegative,
    ckFloat,
    ckDecimal,
    ckText,
    ckBytes,
    ckBoolean,
    ckNull,
    ckArray,
    ckMap,
    ckDiscardedKey
  );

  // A flat list of the validated items. Next skips a whole value, including its children.
  // A map stores each text key immediately before its value.
  TCborItem = record
    Kind: TCborKind;
    Argument: UInt64;
    Text: string;
    Bytes: TBytes;
    Next: Integer;
  end;

  TCborSerialReader = class(TSerialReader)
  private
    FData: TBytes;
    FOffset: Integer;
    FItems: TArray<TCborItem>;
    FCount: Integer;
    FCurrent: Integer;
    FEnds: TArray<Integer>;
    FDepth: Integer;
    procedure Stop(Kind: TSerialErrorKind; const Message: string);
    procedure Syntax(const Message: string);
    procedure ReadHead(out Major, Additional: Integer; out Argument: UInt64);
    function Take(Count: UInt64): Integer;
    function AtBreak: Boolean;
    function NextChunk(Kind: Integer; out Count: UInt64): Boolean;
    function TakeText(Count: UInt64): string;
    function ReadText(Additional: Integer; Count: UInt64): string;
    function ReadByteString(Additional: Integer; Count: UInt64): TBytes;
    function AddItem(Kind: TCborKind): Integer;
    procedure ParseValue(Depth: Integer; InsideTag: Boolean = False);
    procedure ParseContainer(IsMap, Indefinite: Boolean; Count: UInt64; Depth: Integer);
    procedure ParseSimple(Item, Additional: Integer; Argument: UInt64);
    function HasItem: Boolean;
    function CurrentKind(AllowDecimal: Boolean = False): TCborKind;
    function Found: string;
    function IntegerText(Index: Integer): string;
    function NumberText: string;
    function ReadDecimal(out V: Currency): Boolean;
    function TryNumber(out V: Double): Boolean;
    procedure EnterContainer(IsMap: Boolean);
    procedure LeaveContainer;
    function Mismatch(const Expected: string): Boolean;
    function OutOfRange(const TypeName: string): Boolean;
    function Invalid(const Message: string): Boolean;
  public
    constructor Create(const Data: TBytes; const Options: TSerialOptions);
    function Peek: TSerialKind; override;
    function BeginObject: Boolean; override;
    function NextName(out Name: string): Boolean; override;
    function BeginArray: Boolean; override;
    function NextElement: Boolean; override;
    function TryReadNull: Boolean; override;
    function ReadBoolean(out V: Boolean): Boolean; override;
    function ReadInt64(out V: Int64): Boolean; override;
    function ReadUInt64(out V: UInt64): Boolean; override;
    function ReadDouble(out V: Double): Boolean; override;
    function ReadSingle(out V: Single): Boolean; override;
    function ReadCurrency(out V: Currency): Boolean; override;
    function ReadString(out V: string): Boolean; override;
    function ReadBytes(out V: TBytes): Boolean; override;
    function ReadDateTime(out V: TDateTime): Boolean; override;
    function ReadInstant(out V: TInstant): Boolean; override;
    function ReadNumberText(out Text: string): Boolean; override;
    function PeekObjectKey(const Key: string; out Value: string): Boolean; override;
    procedure Skip; override;
    procedure Finish; override;
    function Format: TSerialFormat; override;
  end;

constructor TCborSerialReader.Create(const Data: TBytes; const Options: TSerialOptions);
begin
  inherited Create(CborOptions(Options));
  FData := Data;
  ParseValue(0);
  if FOffset <> Length(FData) then
    Syntax('unexpected data after the top-level value');
  FData := nil;
end;

procedure TCborSerialReader.Stop(Kind: TSerialErrorKind; const Message: string);
begin
  raise ESerializationError.Create(ErrorsAnd(TSerialError.Create(Path, Kind, Message)));
end;

procedure TCborSerialReader.Syntax(const Message: string);
begin
  Stop(TSerialErrorKind.sekSyntax, Message + ' (byte ' + IntToStr(FOffset) + ')');
end;

// Bounds are checked before narrowing the declared length or allocating anything.
function TCborSerialReader.Take(Count: UInt64): Integer;
begin
  if Count > UInt64(Length(FData) - FOffset) then
    Syntax('unexpected end of CBOR data');
  Result := FOffset;
  Inc(FOffset, Integer(Count));
end;

procedure TCborSerialReader.ReadHead(out Major, Additional: Integer; out Argument: UInt64);
begin
  var Head := FData[Take(1)];
  Major := Head shr 5;
  Additional := Head and $1F;
  Argument := UInt64(Additional);
  if Additional in [24..27] then
  begin
    var Width := CborArgumentWidth(Additional);
    var Start := Take(UInt64(Width));
    Argument := 0;
    for var I := Start to Start + Width - 1 do
      Argument := (Argument shl 8) or UInt64(FData[I]);
  end
  else if Additional in [28..30] then
    Syntax('reserved CBOR additional information');
end;

function TCborSerialReader.AtBreak: Boolean;
begin
  Result := (FOffset < Length(FData)) and (FData[FOffset] = CborBreak);
end;

function TCborSerialReader.NextChunk(Kind: Integer; out Count: UInt64): Boolean;
begin
  if AtBreak then
  begin
    Inc(FOffset);
    Count := 0;
    Exit(False);
  end;
  var Major: Integer;
  var Additional: Integer;
  ReadHead(Major, Additional, Count);
  if (Major <> Kind) or (Additional = CborIndefinite) then
    Syntax('invalid CBOR string chunk');
  Result := True;
end;

function TCborSerialReader.TakeText(Count: UInt64): string;
begin
  var Start := Take(Count);
  try
    Result := TEncoding.UTF8Strict.GetString(FData, Start, Integer(Count));
  except
    on E: EEncodingError do
    begin
      Syntax('invalid UTF-8 text');
      Result := '';
    end;
  end;
end;

function TCborSerialReader.ReadText(Additional: Integer; Count: UInt64): string;
begin
  if Additional <> CborIndefinite then
    Exit(TakeText(Count));
  var Builder := TStringBuilder.Create;
  try
    while NextChunk(CborText, Count) do
      Builder.Append(TakeText(Count));
    Result := Builder.ToString;
  finally
    Builder.Free;
  end;
end;

function TCborSerialReader.ReadByteString(Additional: Integer; Count: UInt64): TBytes;
begin
  if Additional <> CborIndefinite then
  begin
    var Start := Take(Count);
    Exit(Copy(FData, Start, Integer(Count)));
  end;
  var Stream := TMemoryStream.Create;
  while NextChunk(CborBytes, Count) do
  begin
    var Start := Take(Count);
    if Count > 0 then
      Stream.WriteBuffer(FData, Start, Integer(Count));
  end;
  Result := Stream.ToBytes;
end;

function TCborSerialReader.AddItem(Kind: TCborKind): Integer;
begin
  if FCount = Length(FItems) then
    SetLength(FItems, Min(Int64(High(Integer)), Int64(FCount) * 2 + 8));
  Result := FCount;
  Inc(FCount);
  FItems[Result].Kind := Kind;
  FItems[Result].Next := FCount;
end;

// Convert binary16 directly to binary64, preserving signed zero and classifying specials.
function CborHalfToDouble(Bits: UInt64): Double;
begin
  var Sign := (Bits and $8000) shl 48;
  var Exponent := Integer((Bits shr 10) and $1F);
  var Fraction := Bits and $3FF;
  if Exponent = 31 then
    Exit(BitsToDouble(Sign or $7FF0000000000000 or (Fraction shl 42)));
  if Exponent = 0 then
  begin
    if Fraction = 0 then
      Exit(BitsToDouble(Sign));
    // Normalize a subnormal before applying the binary64 exponent bias.
    Exponent := 1;
    while Fraction < $400 do
    begin
      Fraction := Fraction shl 1;
      Dec(Exponent);
    end;
    Fraction := Fraction and $3FF;
  end;
  Result := BitsToDouble(Sign or (UInt64(Exponent + 1008) shl 52) or (Fraction shl 42));
end;

procedure TCborSerialReader.ParseSimple(Item, Additional: Integer; Argument: UInt64);
begin
  if Additional in [CborHalf, CborSingle, CborDouble] then
  begin
    FItems[Item].Kind := TCborKind.ckFloat;
    case Additional of
      CborHalf: Argument := DoubleToBits(CborHalfToDouble(Argument));
      CborSingle: Argument := DoubleToBits(Double(BitsToSingle(Cardinal(Argument))));
    end;
    FItems[Item].Argument := Argument;
  end
  else if Additional in [CborFalse, CborTrue] then
  begin
    FItems[Item].Kind := TCborKind.ckBoolean;
    FItems[Item].Argument := Argument;
  end
  else if Additional = CborNull then
    FItems[Item].Kind := TCborKind.ckNull
  else if Additional = CborIndefinite then
    Syntax('unexpected CBOR break')
  else if (Additional = 24) and (Argument < 32) then
    Syntax('invalid two-byte CBOR simple value')
  else
    Stop(TSerialErrorKind.sekInvalidValue, 'unsupported CBOR simple value ' + IntToStr(Argument));
end;

procedure TCborSerialReader.ParseContainer(
  IsMap, Indefinite: Boolean;
  Count: UInt64;
  Depth: Integer
);
begin
  if Depth >= Options.MaxDepth then
    Stop(
      TSerialErrorKind.sekDepth,
      'maximum nesting depth of ' + IntToStr(Options.MaxDepth) + ' exceeded'
    );
  if not Indefinite then
  begin
    var Remaining := UInt64(Length(FData) - FOffset);
    if IsMap then
      Remaining := Remaining div 2;
    if Count > Remaining then
      Syntax('unexpected end of CBOR data');
  end;

  Entered(IsMap);
  var Keys: TDictionary<string, Integer> := nil;
  try
    while (Indefinite and not AtBreak) or (not Indefinite and (Count > 0)) do
    begin
      if IsMap then
      begin
        var Major: Integer;
        var Additional: Integer;
        var Size: UInt64;
        ReadHead(Major, Additional, Size);
        if Major <> CborText then
          Stop(TSerialErrorKind.sekInvalidValue, 'expected a string as a CBOR map key');
        var Name := ReadText(Additional, Size);
        Named(Name);
        if Keys = nil then
          Keys := TDictionary<string, Integer>.Create;
        var Previous: Integer;
        if Keys.TryGetValue(Name, Previous) then
        begin
          if Options.DuplicateKeys = TSerialDuplicateKeys.sdError then
            Syntax('duplicate object key ''' + ShownValue(Name) + '''');
          FItems[Previous].Kind := TCborKind.ckDiscardedKey;
        end;
        var Key := AddItem(TCborKind.ckText);
        FItems[Key].Text := Name;
        Keys.AddOrSetValue(Name, Key);
      end
      else
        NextIndex;
      ParseValue(Depth + 1);
      if not Indefinite then
        Dec(Count);
    end;
  finally
    Keys.Free;
  end;
  if Indefinite then
    Inc(FOffset);
  Left;
end;

procedure TCborSerialReader.ParseValue(Depth: Integer; InsideTag: Boolean);
begin
  var Major: Integer;
  var Additional: Integer;
  var Argument: UInt64;
  ReadHead(Major, Additional, Argument);
  var Indefinite := Additional = CborIndefinite;
  if Indefinite and ((Major < CborBytes) or (Major = CborTag)) then
    Syntax('invalid indefinite-length CBOR item');
  var Item: Integer;
  case Major of
    CborUnsigned, CborNegative:
    begin
      if Major = CborUnsigned then
        Item := AddItem(TCborKind.ckUnsigned)
      else
        Item := AddItem(TCborKind.ckNegative);
      FItems[Item].Argument := Argument;
    end;
    CborBytes:
    begin
      Item := AddItem(TCborKind.ckBytes);
      FItems[Item].Bytes := ReadByteString(Additional, Argument);
    end;
    CborText:
    begin
      Item := AddItem(TCborKind.ckText);
      FItems[Item].Text := ReadText(Additional, Argument);
    end;
    CborArray, CborMap:
    begin
      if Major = CborArray then
        Item := AddItem(TCborKind.ckArray)
      else
        Item := AddItem(TCborKind.ckMap);
      ParseContainer(Major = CborMap, Indefinite, Argument, Depth);
      FItems[Item].Next := FCount;
    end;
    CborTag:
    begin
      if InsideTag or (Argument <> CborDecimalFraction) then
        Stop(TSerialErrorKind.sekInvalidValue, 'unsupported CBOR tag ' + IntToStr(Argument));
      // The consumer determines whether a decimal fraction is valid at this position.
      Item := AddItem(TCborKind.ckDecimal);
      ParseValue(Depth, True);
      FItems[Item].Next := FCount;
    end;
    CborSimple:
      ParseSimple(AddItem(TCborKind.ckNull), Additional, Argument);
  end;
end;

function TCborSerialReader.HasItem: Boolean;
begin
  Result := (FCurrent < FCount) and ((FDepth = 0) or (FCurrent < FEnds[FDepth - 1]));
end;

function TCborSerialReader.CurrentKind(AllowDecimal: Boolean): TCborKind;
begin
  if not HasItem then
    Stop(TSerialErrorKind.sekInvalidValue, 'invalid reader call: there is no value to read here');
  Result := FItems[FCurrent].Kind;
  if (Result = TCborKind.ckDecimal) and not AllowDecimal then
    Stop(TSerialErrorKind.sekInvalidValue, 'unsupported CBOR tag 4');
end;

function TCborSerialReader.Peek: TSerialKind;
begin
  case CurrentKind of
    TCborKind.ckUnsigned, TCborKind.ckNegative, TCborKind.ckFloat: Result := TSerialKind.skNumber;
    TCborKind.ckText, TCborKind.ckBytes: Result := TSerialKind.skString;
    TCborKind.ckBoolean: Result := TSerialKind.skBoolean;
    TCborKind.ckNull: Result := TSerialKind.skNull;
    TCborKind.ckArray: Result := TSerialKind.skArray;
    TCborKind.ckMap: Result := TSerialKind.skObject;
  else
    Stop(TSerialErrorKind.sekInvalidValue, 'invalid reader call: there is no value to read here');
    Result := TSerialKind.skNull;
  end;
end;

function TCborSerialReader.Found: string;
begin
  if CurrentKind = TCborKind.ckBytes then
    Exit('a byte string');
  case Peek of
    TSerialKind.skNumber: Result := 'a number';
    TSerialKind.skString: Result := 'a string';
    TSerialKind.skBoolean: Result := 'a boolean';
    TSerialKind.skNull: Result := 'null';
    TSerialKind.skArray: Result := 'an array';
    TSerialKind.skObject: Result := 'an object';
  else
    Result := '';
  end;
end;

function TCborSerialReader.Mismatch(const Expected: string): Boolean;
begin
  AddError(TSerialErrorKind.sekTypeMismatch, Path, 'expected ' + Expected + ' but found ' + Found);
  Skip;
  Result := False;
end;

function TCborSerialReader.OutOfRange(const TypeName: string): Boolean;
begin
  AddError(
    TSerialErrorKind.sekOutOfRange,
    Path,
    NumberText + ' is out of range for `' + TypeName + '`'
  );
  Skip;
  Result := False;
end;

function TCborSerialReader.Invalid(const Message: string): Boolean;
begin
  AddError(TSerialErrorKind.sekInvalidValue, Path, Message);
  Skip;
  Result := False;
end;

procedure TCborSerialReader.EnterContainer(IsMap: Boolean);
begin
  if FDepth = Length(FEnds) then
    SetLength(FEnds, FDepth + 1);
  FEnds[FDepth] := FItems[FCurrent].Next;
  Inc(FDepth);
  Inc(FCurrent);
  Entered(IsMap);
end;

procedure TCborSerialReader.LeaveContainer;
begin
  Dec(FDepth);
  Left;
end;

function TCborSerialReader.BeginObject: Boolean;
begin
  if CurrentKind <> TCborKind.ckMap then
    Exit(Mismatch('an object'));
  EnterContainer(True);
  Result := True;
end;

function TCborSerialReader.NextName(out Name: string): Boolean;
begin
  Name := '';
  if not InObject then
    Stop(TSerialErrorKind.sekInvalidValue, 'invalid reader call: a key is read only in an object');
  var Limit := FEnds[FDepth - 1];
  while (FCurrent < Limit) and (FItems[FCurrent].Kind = TCborKind.ckDiscardedKey) do
    FCurrent := FItems[FCurrent + 1].Next;
  if FCurrent = Limit then
  begin
    LeaveContainer;
    Exit(False);
  end;
  Name := FItems[FCurrent].Text;
  Inc(FCurrent);
  Named(Name);
  Result := True;
end;

function TCborSerialReader.BeginArray: Boolean;
begin
  if CurrentKind <> TCborKind.ckArray then
    Exit(Mismatch('an array'));
  EnterContainer(False);
  Result := True;
end;

function TCborSerialReader.NextElement: Boolean;
begin
  if not InArray then
    Stop(
      TSerialErrorKind.sekInvalidValue,
      'invalid reader call: an element is read only in an array'
    );
  if FCurrent = FEnds[FDepth - 1] then
  begin
    LeaveContainer;
    Exit(False);
  end;
  NextIndex;
  Result := True;
end;

function TCborSerialReader.TryReadNull: Boolean;
begin
  Result := HasItem and (FItems[FCurrent].Kind = TCborKind.ckNull);
  if Result then
    Skip;
end;

function TCborSerialReader.ReadBoolean(out V: Boolean): Boolean;
begin
  V := False;
  if CurrentKind <> TCborKind.ckBoolean then
    Exit(Mismatch('a boolean'));
  V := FItems[FCurrent].Argument = CborTrue;
  Skip;
  Result := True;
end;

function TCborSerialReader.ReadInt64(out V: Int64): Boolean;
begin
  V := 0;
  var Kind := CurrentKind;
  if not (Kind in [TCborKind.ckUnsigned, TCborKind.ckNegative]) then
    Exit(Mismatch('an integer'));
  var Argument := FItems[FCurrent].Argument;
  if Argument > UInt64(High(Int64)) then
    Exit(OutOfRange('Int64'));
  if Kind = TCborKind.ckNegative then
    V := -1 - Int64(Argument)
  else
    V := Int64(Argument);
  Skip;
  Result := True;
end;

function TCborSerialReader.ReadUInt64(out V: UInt64): Boolean;
begin
  V := 0;
  var Kind := CurrentKind;
  if Kind = TCborKind.ckNegative then
    Exit(OutOfRange('UInt64'));
  if Kind <> TCborKind.ckUnsigned then
    Exit(Mismatch('an integer'));
  V := FItems[FCurrent].Argument;
  Skip;
  Result := True;
end;

function TCborSerialReader.TryNumber(out V: Double): Boolean;
begin
  V := 0;
  var Kind := CurrentKind;
  var Argument := FItems[FCurrent].Argument;
  case Kind of
    TCborKind.ckUnsigned: V := Double(Argument);
    TCborKind.ckNegative:
      if Argument = High(UInt64) then
        V := -18446744073709551616.0
      else
        V := -Double(Argument + 1);
    TCborKind.ckFloat: V := BitsToDouble(Argument);
  else
    Exit(Mismatch('a number'));
  end;
  Result := True;
end;

function TCborSerialReader.ReadDouble(out V: Double): Boolean;
begin
  Result := TryNumber(V);
  if Result then
    Skip;
end;

function TCborSerialReader.ReadSingle(out V: Single): Boolean;
begin
  V := 0;
  var D: Double;
  if not TryNumber(D) then
    Exit(False);
  var S := Single(D);
  if IsInfinite(S) and not IsInfinite(D) then
    Exit(OutOfRange('Single'));
  V := S;
  Skip;
  Result := True;
end;

// Scale a bounded decimal significand, then reuse the exact Currency parser.
function CborCurrencyText(const Mantissa: string; Exponent: Int64): string;
begin
  if Mantissa = '0' then
    Exit('0');
  var Negative := Mantissa[1] = '-';
  var Digits := Mantissa;
  if Negative then
    Delete(Digits, 1, 1);
  // Bound the point before narrowing the exponent. A nonzero value fits between
  // 15 whole digits and the fourth fractional digit.
  var Count := Length(Digits);
  if (Exponent > 15 - Count) or (Exponent < -3 - Count) then
    Exit('');
  var Point := Count + Integer(Exponent);
  var Last := Length(Digits);
  while (Last > Point) and (Digits[Last] = '0') do
    Dec(Last);
  if Last - Point > 4 then
    Exit('');
  Digits := Copy(Digits, 1, Last);
  if Point <= 0 then
    Result := '0.' + StringOfChar('0', -Point) + Digits
  else if Point >= Last then
    Result := Digits + StringOfChar('0', Point - Last)
  else
    Result := Copy(Digits, 1, Point) + '.' + Copy(Digits, Point + 1, Last - Point);
  if Negative then
    Result := '-' + Result;
end;

function TCborSerialReader.ReadDecimal(out V: Currency): Boolean;
begin
  V := 0;
  var Body := FCurrent + 1;
  const IntegerKinds = [TCborKind.ckUnsigned, TCborKind.ckNegative];
  if (FItems[Body].Kind <> TCborKind.ckArray) or (FItems[Body].Next <> Body + 3) or
      not (FItems[Body + 1].Kind in IntegerKinds) or
      not (FItems[Body + 2].Kind in IntegerKinds) then
    Exit(Invalid('CBOR decimal fraction must contain an array of two integers'));

  var E := FItems[Body + 1];
  var M := IntegerText(Body + 2);
  var Text := '';
  if M = '0' then
    Text := '0'
  else if E.Argument <= UInt64(High(Int64)) then
  begin
    var Exponent := Int64(E.Argument);
    if E.Kind = TCborKind.ckNegative then
      Exponent := -1 - Exponent;
    Text := CborCurrencyText(M, Exponent);
  end;
  Result := TryParseCurrency(Text, V);
  if not Result then
    AddError(
      TSerialErrorKind.sekOutOfRange,
      Path,
      '[' + IntegerText(Body + 1) + ', ' + M + '] cannot be represented as `Currency`'
    );
  Skip;
end;

function TCborSerialReader.ReadCurrency(out V: Currency): Boolean;
begin
  V := 0;
  case CurrentKind(True) of
    TCborKind.ckDecimal:
      Exit(ReadDecimal(V));
    TCborKind.ckUnsigned, TCborKind.ckNegative:
      if not TryParseCurrency(NumberText, V) then
        Exit(OutOfRange('Currency'));
    TCborKind.ckFloat:
    begin
      var InRange: Boolean;
      if not TSerialRules.TryFloatToCurrency(
        BitsToDouble(FItems[FCurrent].Argument),
        V,
        InRange
      ) then
      begin
        if not InRange then
          Exit(OutOfRange('Currency'));
        AddError(
          TSerialErrorKind.sekOutOfRange,
          Path,
          NumberText + ' cannot be represented as `Currency`'
        );
        Skip;
        Exit(False);
      end;
    end;
  else
    Exit(Mismatch('a number'));
  end;
  Skip;
  Result := True;
end;

function TCborSerialReader.ReadString(out V: string): Boolean;
begin
  V := '';
  if CurrentKind <> TCborKind.ckText then
    Exit(Mismatch('a string'));
  V := FItems[FCurrent].Text;
  Skip;
  Result := True;
end;

function TCborSerialReader.ReadBytes(out V: TBytes): Boolean;
begin
  V := nil;
  if CurrentKind <> TCborKind.ckBytes then
    Exit(Mismatch('a byte string'));
  V := FItems[FCurrent].Bytes;
  Skip;
  Result := True;
end;

function TCborSerialReader.ReadDateTime(out V: TDateTime): Boolean;
begin
  V := 0;
  if CurrentKind <> TCborKind.ckText then
    Exit(Mismatch('a string'));
  var Text := FItems[FCurrent].Text;
  if not TSerialRules.TryStringToDateTime(Text, V) then
  begin
    V := 0;
    Exit(Invalid('''' + ShownValue(Text) + ''' is not a valid date and time'));
  end;
  Skip;
  Result := True;
end;

function TCborSerialReader.ReadInstant(out V: TInstant): Boolean;
begin
  V := Default(TInstant);
  if CurrentKind <> TCborKind.ckText then
    Exit(Mismatch('a string'));
  var Text := FItems[FCurrent].Text;
  if not TInstant.TryParse(Text, V) then
  begin
    V := Default(TInstant);
    Exit(Invalid('''' + ShownValue(Text) + ''' is not a valid RFC 3339 date and time'));
  end;
  Skip;
  Result := True;
end;

function TCborSerialReader.IntegerText(Index: Integer): string;
begin
  var Argument := FItems[Index].Argument;
  if FItems[Index].Kind = TCborKind.ckUnsigned then
    Result := IntToStr(Argument)
  else if Argument = High(UInt64) then
    Result := '-18446744073709551616'
  else
    Result := '-' + IntToStr(Argument + 1);
end;

function TCborSerialReader.NumberText: string;
begin
  case CurrentKind of
    TCborKind.ckUnsigned, TCborKind.ckNegative: Result := IntegerText(FCurrent);
    TCborKind.ckFloat: Result := FloatToStr(BitsToDouble(FItems[FCurrent].Argument));
  else
    Result := '';
  end;
end;

function TCborSerialReader.ReadNumberText(out Text: string): Boolean;
begin
  Text := '';
  if Peek <> TSerialKind.skNumber then
    Exit(Mismatch('a number'));
  Text := NumberText;
  Skip;
  Result := True;
end;

function TCborSerialReader.PeekObjectKey(const Key: string; out Value: string): Boolean;
begin
  Value := '';
  if not HasItem or (CurrentKind <> TCborKind.ckMap) then
    Exit(False);
  var Limit := FItems[FCurrent].Next;
  var I := FCurrent + 1;
  while I < Limit do
  begin
    var Next := I + 1;
    if (FItems[I].Kind = TCborKind.ckText) and (FItems[I].Text = Key) then
    begin
      if FItems[Next].Kind <> TCborKind.ckText then
        Exit(False);
      Value := FItems[Next].Text;
      Exit(True);
    end;
    I := FItems[Next].Next;
  end;
  Result := False;
end;

procedure TCborSerialReader.Skip;
begin
  if not HasItem then
    Stop(TSerialErrorKind.sekInvalidValue, 'invalid reader call: there is no value to skip here');
  FCurrent := FItems[FCurrent].Next;
end;

procedure TCborSerialReader.Finish;
begin
  if (FCurrent <> FCount) or (FDepth <> 0) then
    Stop(TSerialErrorKind.sekInvalidValue, 'invalid reader call: the value is not read to its end');
  inherited Finish;
end;

function TCborSerialReader.Format: TSerialFormat;
begin
  Result := TSerialFormat.sfCbor;
end;
