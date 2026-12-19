unit Puy.Cbor;

interface

uses
  Puy.Serialization,
  System.SysUtils;

type
  TCbor = class sealed
  public
    class function Serialize<T>(const Value: T): TBytes; overload; static;
    class function Serialize<T>(const Value: T; const Options: TSerialOptions): TBytes;
        overload; static;
    class function Deserialize<T>(const Data: TBytes): T; overload; static;
    class function Deserialize<T>(const Data: TBytes; const Options: TSerialOptions): T;
        overload; static;
    class function SerializeObject(const Obj: TObject): TBytes; overload; static;
    class function SerializeObject(const Obj: TObject; const Options: TSerialOptions): TBytes;
        overload; static;
    class function DeserializeObject(const Data: TBytes; AClass: TClass): TObject;
        overload; static;
    class function DeserializeObject(
      const Data: TBytes;
      AClass: TClass;
      const Options: TSerialOptions
    ): TObject; overload; static;
  end;

implementation

uses
  System.Classes,
  System.Generics.Collections,
  System.Math,
  System.Rtti;

const
  CborUnsigned = 0;
  CborNegative = 1;
  CborBytes = 2;
  CborText = 3;
  CborArray = 4;
  CborMap = 5;
  CborTag = 6;
  CborDecimalFraction = 4;
  CborSimple = 7;
  CborIndefinite = 31;
  CborBreak = $FF;
  CborFalse = 20;
  CborTrue = 21;
  CborNull = 22;
  CborHalf = 25;
  CborSingle = 26;
  CborDouble = 27;
  CborMaxDepth = 512;

  CborShapes = [
    TSerialShape.ssNested,
    TSerialShape.ssArray,
    TSerialShape.ssMap,
    TSerialShape.ssNull
  ];

function CborArgumentWidth(Additional: Integer): Integer;
begin
  if Additional in [24..27] then
    Result := 1 shl (Additional - 24)
  else
    Result := 0;
end;

function CborOptions(const Options: TSerialOptions): TSerialOptions;
begin
  Result := Options;
  if (Result.MaxDepth <= 0) or (Result.MaxDepth > CborMaxDepth) then
    Result.MaxDepth := CborMaxDepth;
end;

{$I Puy.Cbor/TCborSerialWriter.Implementation.inc}
{$I Puy.Cbor/TCborSerialReader.Implementation.inc}

class function TCbor.Serialize<T>(const Value: T): TBytes;
begin
  Result := Serialize<T>(Value, TSerialOptions.Default);
end;

class function TCbor.Serialize<T>(const Value: T; const Options: TSerialOptions): TBytes;
begin
  var W := TCborSerialWriter.Create(Options);
  SerialWrite<T>(W, Value, CborShapes);
  Result := W.ToBytes;
end;

class function TCbor.Deserialize<T>(const Data: TBytes): T;
begin
  Result := Deserialize<T>(Data, TSerialOptions.Default);
end;

class function TCbor.Deserialize<T>(const Data: TBytes; const Options: TSerialOptions): T;
begin
  var R := TCborSerialReader.Create(Data, Options);
  Result := System.Default(T);
  try
    SerialRead<T>(R, Result, CborShapes);
    R.Finish;
  except
    if not IsRefCountedObject(Result) then
      FreeIfClass(Result);
    Result := System.Default(T);
    raise;
  end;
end;

class function TCbor.SerializeObject(const Obj: TObject): TBytes;
begin
  Result := SerializeObject(Obj, TSerialOptions.Default);
end;

class function TCbor.SerializeObject(const Obj: TObject; const Options: TSerialOptions): TBytes;
begin
  var W := TCborSerialWriter.Create(Options);
  TSerialRtti.Write(W, TValue.From<TObject>(Obj));
  Result := W.ToBytes;
end;

class function TCbor.DeserializeObject(const Data: TBytes; AClass: TClass): TObject;
begin
  Result := DeserializeObject(Data, AClass, TSerialOptions.Default);
end;

class function TCbor.DeserializeObject(
  const Data: TBytes;
  AClass: TClass;
  const Options: TSerialOptions
): TObject;
begin
  if AClass = nil then
    raise EArgumentException.Create('the class of TCbor.DeserializeObject is nil');
  var R := TCborSerialReader.Create(Data, Options);
  var Context := TRttiContext.Create;
  var V := TSerialRtti.Read(R, Context.GetType(AClass));
  try
    R.Finish;
  except
    var O := V.AsObject;
    if (O <> nil) and not IsRefCountedObject(O) then
      O.Free;
    raise;
  end;
  Result := V.AsObject;
end;

end.
