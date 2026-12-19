type
  TCborSerialWriter = class(TSerialWriter)
  private
    FOutput: TMemoryStream;
    FHeader: TBytes;
    FIndefinite: TArray<Boolean>;
    FDepth: Integer;
    procedure WriteArgument(Major, Additional: Integer; Argument: UInt64);
    procedure WriteHead(Major: Integer; Argument: UInt64);
    procedure WriteInteger(V: Int64);
    procedure WritePayload(Major: Integer; const Data: TBytes);
    procedure WriteText(const V: string);
    procedure OpenContainer(IsMap, Indefinite: Boolean);
    procedure CloseContainer;
  public
    constructor Create(const Options: TSerialOptions);
    procedure BeginObject(const TypeName: string); override;
    procedure WriteName(const Name: string); override;
    procedure EndObject; override;
    procedure BeginArray(Count: Int64); override;
    procedure EndArray; override;
    procedure WriteNull; override;
    procedure WriteBoolean(V: Boolean); override;
    procedure WriteInt64(V: Int64); override;
    procedure WriteUInt64(V: UInt64); override;
    procedure WriteDouble(V: Double); override;
    procedure WriteSingle(V: Single); override;
    procedure WriteCurrency(V: Currency); override;
    procedure WriteString(const V: string); override;
    procedure WriteBytes(const V: TBytes); override;
    procedure WriteDateTime(V: TDateTime); override;
    procedure WriteInstant(V: TInstant); override;
    procedure WriteEnum(const Name: string; Ordinal: Int64); override;
    function Format: TSerialFormat; override;
    function ToBytes: TBytes;
  end;

constructor TCborSerialWriter.Create(const Options: TSerialOptions);
begin
  inherited Create(CborOptions(Options));
  FOutput := TMemoryStream.Create;
  SetLength(FHeader, 9);
end;

procedure TCborSerialWriter.WriteArgument(Major, Additional: Integer; Argument: UInt64);
begin
  var Width := CborArgumentWidth(Additional);
  FHeader[0] := Byte((Major shl 5) or Additional);
  for var I := Width downto 1 do
  begin
    FHeader[I] := Byte(Argument and $FF);
    Argument := Argument shr 8;
  end;
  FOutput.WriteBuffer(FHeader, Width + 1);
end;

procedure TCborSerialWriter.WriteHead(Major: Integer; Argument: UInt64);
begin
  var Additional: Integer;
  if Argument < 24 then
    Additional := Integer(Argument)
  else if Argument <= High(Byte) then
    Additional := 24
  else if Argument <= High(Word) then
    Additional := 25
  else if Argument <= High(Cardinal) then
    Additional := 26
  else
    Additional := 27;
  WriteArgument(Major, Additional, Argument);
end;

procedure TCborSerialWriter.WritePayload(Major: Integer; const Data: TBytes);
begin
  WriteHead(Major, UInt64(Length(Data)));
  if Length(Data) > 0 then
    FOutput.WriteBuffer(Data, Length(Data));
end;

procedure TCborSerialWriter.WriteText(const V: string);
begin
  var Data: TBytes := nil;
  try
    Data := TEncoding.UTF8Strict.GetBytes(V);
  except
    on E: EEncodingError do
      Fail(TSerialErrorKind.sekInvalidValue, 'invalid UTF-8 text: ' + E.Message);
  end;
  WritePayload(CborText, Data);
end;

procedure TCborSerialWriter.OpenContainer(IsMap, Indefinite: Boolean);
begin
  if FDepth = Length(FIndefinite) then
    SetLength(FIndefinite, FDepth + 1);
  FIndefinite[FDepth] := Indefinite;
  Inc(FDepth);
  Opened(IsMap);
end;

procedure TCborSerialWriter.CloseContainer;
begin
  Dec(FDepth);
  if FIndefinite[FDepth] then
    FOutput.WriteBufferData(Byte(CborBreak));
  Closed;
end;

procedure TCborSerialWriter.BeginObject(const TypeName: string);
begin
  CheckDepth;
  // The writer contract does not give the number of keys.
  FOutput.WriteBufferData(Byte((CborMap shl 5) or CborIndefinite));
  OpenContainer(True, True);
end;

procedure TCborSerialWriter.WriteName(const Name: string);
begin
  Named(Name);
  WriteText(Name);
end;

procedure TCborSerialWriter.EndObject;
begin
  CloseContainer;
end;

procedure TCborSerialWriter.BeginArray(Count: Int64);
begin
  CheckDepth;
  if Count < 0 then
    FOutput.WriteBufferData(Byte((CborArray shl 5) or CborIndefinite))
  else
    WriteHead(CborArray, UInt64(Count));
  OpenContainer(False, Count < 0);
end;

procedure TCborSerialWriter.EndArray;
begin
  CloseContainer;
end;

procedure TCborSerialWriter.WriteNull;
begin
  WriteHead(CborSimple, CborNull);
  Written;
end;

procedure TCborSerialWriter.WriteBoolean(V: Boolean);
begin
  if V then
    WriteHead(CborSimple, CborTrue)
  else
    WriteHead(CborSimple, CborFalse);
  Written;
end;

procedure TCborSerialWriter.WriteInteger(V: Int64);
begin
  if V < 0 then
    WriteHead(CborNegative, UInt64(-(V + 1)))
  else
    WriteHead(CborUnsigned, UInt64(V));
end;

procedure TCborSerialWriter.WriteInt64(V: Int64);
begin
  WriteInteger(V);
  Written;
end;

procedure TCborSerialWriter.WriteUInt64(V: UInt64);
begin
  WriteHead(CborUnsigned, V);
  Written;
end;

procedure TCborSerialWriter.WriteDouble(V: Double);
begin
  WriteArgument(CborSimple, CborDouble, DoubleToBits(V));
  Written;
end;

procedure TCborSerialWriter.WriteSingle(V: Single);
begin
  WriteDouble(V);
end;

procedure TCborSerialWriter.WriteCurrency(V: Currency);
begin
  // TValue formats the exact decimal digits with trailing fractional zeros removed.
  var Digits := TValue.From<Currency>(V).ToString;
  var Point := Pos('.', Digits);
  if Point > 0 then
  begin
    CheckDepth;
    WriteHead(CborTag, CborDecimalFraction);
    WriteHead(CborArray, 2);
    WriteInteger(Point - Length(Digits));
    Delete(Digits, Point, 1);
  end;
  WriteInteger(StrToInt64(Digits));
  Written;
end;

procedure TCborSerialWriter.WriteString(const V: string);
begin
  WriteText(V);
  Written;
end;

procedure TCborSerialWriter.WriteBytes(const V: TBytes);
begin
  WritePayload(CborBytes, V);
  Written;
end;

procedure TCborSerialWriter.WriteDateTime(V: TDateTime);
begin
  WriteString(DateTimeText(V));
end;

procedure TCborSerialWriter.WriteInstant(V: TInstant);
begin
  WriteString(V.ToString);
end;

procedure TCborSerialWriter.WriteEnum(const Name: string; Ordinal: Int64);
begin
  WriteString(Name);
end;

function TCborSerialWriter.Format: TSerialFormat;
begin
  Result := TSerialFormat.sfCbor;
end;

function TCborSerialWriter.ToBytes: TBytes;
begin
  Result := FOutput.ToBytes;
end;
