program CborRoundtrip;

// Exercise both typed conversion paths, exact encodings, and the shared naming rules.
uses
  Puy.Cbor,
  Puy.Serialization,
  System.DateUtils,
  System.Math,
  System.SysUtils;

type
  TChoice = (First, Second);

  [SerialNaming(TSerialNaming.snCamelCase)]
  TPayload = record
    [JsonName('json_only')]
    UserName: string;
    [SerialName('raw')]
    Data: TBytes;
    IDs: TArray<UInt64>;
    Choice: TChoice;
    [SerialAsOrdinal]
    OrdinalChoice: TChoice;
    Active: Boolean;
    Signed: Int64;
    AtTime: TDateTime;
    AtInstant: TInstant;
    RealValue: Double;
    SmallReal: Single;
    Missing: Nullable<Integer>;
  end;

  TRttiValue = class
  public
    [Required]
    Value: Integer;
    Child: TBytes;
  end;

  TNumber = class;

  [SerialSubtypes(TNumber)]
  [SerialTypeKey('kind')]
  TValueBase = class abstract(TRefObject)
  end;

  [SerialTypeName('number')]
  TNumber = class(TValueBase)
  public
    Value: Integer;
  end;

function Hex(const Data: TBytes): string;
begin
  Result := '';
  for var B in Data do
    Result := Result + IntToHex(B, 2);
end;

begin
  WriteLn(Hex(TCbor.Serialize<Int64>(Low(Int64))));
  WriteLn(Hex(TCbor.Serialize<UInt64>(High(UInt64))));
  WriteLn(Hex(TCbor.Serialize<TArray<Integer>>([0, 23, 24, 256, 65536, -24, -25, -257])));
  WriteLn(Hex(TCbor.Serialize<TArray<Integer>>([])));
  WriteLn(Hex(TCbor.Serialize<TBytes>([$00, $80, $FF])));
  WriteLn(Hex(TCbor.Serialize<string>('水')));
  WriteLn(Hex(TCbor.Serialize<Boolean>(True)));
  WriteLn(Hex(TCbor.Serialize<Boolean>(False)));
  WriteLn(Hex(TCbor.Serialize<Nullable<Integer>>(Default(Nullable<Integer>))));
  WriteLn(Hex(TCbor.Serialize<Nullable<Integer>>(42)));
  WriteLn(Hex(TCbor.Serialize<Single>(1.5)));
  WriteLn(Hex(TCbor.Serialize<Double>(-4.1)));
  WriteLn(Hex(TCbor.Serialize<Double>(Double.FromBits(UInt64($8000000000000000)))));
  WriteLn(IsNan(TCbor.Deserialize<Double>(TCbor.Serialize<Double>(NaN))));
  WriteLn(IsInfinite(TCbor.Deserialize<Double>(TCbor.Serialize<Double>(Infinity))));

  var P := Default(TPayload);
  P.UserName := 'Ada';
  P.Data := [$00, $FF];
  P.IDs := [0, High(UInt64)];
  P.Choice := TChoice.Second;
  P.OrdinalChoice := TChoice.Second;
  P.Active := True;
  P.Signed := Low(Int64);
  P.AtTime := EncodeDate(2026, 12, 14);
  P.AtInstant := TInstant.Parse('2026-12-14T00:00:00.123456789Z');
  P.RealValue := -4.1;
  P.SmallReal := 0.1;
  var Bytes := TCbor.Serialize<TPayload>(P);
  WriteLn(Hex(Bytes));
  var Q := TCbor.Deserialize<TPayload>(Bytes);
  WriteLn(Q.UserName, ' ', Hex(Q.Data), ' ', Length(Q.IDs), ' ', Q.IDs[1]);
  WriteLn(Ord(Q.Choice), ' ', Ord(Q.OrdinalChoice), ' ', Q.Active, ' ', Q.Signed);
  WriteLn(Q.AtTime = P.AtTime, ' ', Q.AtInstant.ToString = P.AtInstant.ToString);
  WriteLn(Q.RealValue = P.RealValue, ' ', Q.SmallReal = P.SmallReal, ' ', Q.Missing.HasValue);

  var Options := TSerialOptions.Default;
  Options.LargeIntegersAsString := True;
  Options.Naming := TSerialNaming.snSnakeCase;
  WriteLn(Hex(TCbor.Serialize<UInt64>(High(UInt64), Options)));
  var Obj := TRttiValue.Create;
  try
    Obj.Value := 7;
    Obj.Child := [$12, $34];
    Bytes := TCbor.SerializeObject(Obj, Options);
    WriteLn(Hex(Bytes));
  finally
    Obj.Free;
  end;
  var ReadBack := TRttiValue(TCbor.DeserializeObject(Bytes, TRttiValue, Options));
  try
    WriteLn(ReadBack.Value, ' ', Hex(ReadBack.Child));
  finally
    ReadBack.Free;
  end;
  WriteLn(Hex(TCbor.SerializeObject(nil)));
  WriteLn(TCbor.DeserializeObject([$F6], TRttiValue) = nil);

  var N := TNumber.Create;
  N.Value := 42;
  WriteLn(Hex(TCbor.Serialize<TValueBase>(N)));
  // The discriminator may follow other properties. The last exact key wins with sdLastWins.
  Options := TSerialOptions.Default;
  Options.DuplicateKeys := TSerialDuplicateKeys.sdLastWins;
  var Base := TCbor.Deserialize<TValueBase>(
    [
      $BF,
      $64,
      $6B,
      $69,
      $6E,
      $64,
      $01,
      $65,
      $56,
      $61,
      $6C,
      $75,
      $65,
      $18,
      $2A,
      $64,
      $6B,
      $69,
      $6E,
      $64,
      $66,
      $6E,
      $75,
      $6D,
      $62,
      $65,
      $72,
      $FF
    ],
    Options
  );
  WriteLn(Base.ClassName, ' ', TNumber(Base).Value);
  var RttiBase := TValueBase(TCbor.DeserializeObject(TCbor.Serialize<TValueBase>(N), TValueBase));
  WriteLn(RttiBase.ClassName, ' ', TNumber(RttiBase).Value);
end.
