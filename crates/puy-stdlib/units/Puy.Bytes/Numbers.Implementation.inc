const
  // The numbers converted at a time into or from a part of an existing array: what a conversion
  // needs besides the arrays does not grow with them
  ChunkCount = 4096;

procedure CheckElements(Size, Index, Count: Integer);
begin
  if (Index < 0) or (Count < 0) or (Int64(Index) + Count > Size) then
    raise ERangeError.Create(
      'values ' + IntToStr(Index) + '..' + IntToStr(Int64(Index) + Count - 1) +
          ' are out of an array of ' + IntToStr(Size) + ' values'
    );
end;

// How many numbers of Size bytes make up all of Data
function CountOf(const Data: TBytes; Size: Integer): Integer;
begin
  if Length(Data) mod Size <> 0 then
    raise EArgumentException.Create(
      IntToStr(Length(Data)) + ' bytes cannot be split into values of ' + IntToStr(Size) + ' bytes'
    );
  Result := Length(Data) div Size;
end;

// Before a conversion of Count numbers that holds BytesEach bytes for each of them at one time:
// EOutOfMemory now if they do not fit, and not after they were allocated. A small one is not worth
// the call.
procedure CheckRoom(Count, BytesEach: Integer);
begin
  if Count > ChunkCount then
    CheckMemory(Int64(Count) * BytesEach);
end;

function ChunkSize(Left: Integer): Integer;
begin
  Result := Left;
  if Result > ChunkCount then
    Result := ChunkCount;
end;

procedure Place<T>(const Part: TArray<T>; var Values: TArray<T>; Index: Integer);
begin
  for var I := 0 to High(Part) do
    Values[Index + I] := Part[I];
end;

// Word

function BytesToWords(const Data: TBytes; Order: TByteOrder): TArray<Word>;
begin
  var Count := CountOf(Data, SizeOf(Word));
  CheckRoom(Count, SizeOf(Word) + SizeOf(Int64));
  Result := DecodeU16(Data, 0, Count, Order = TByteOrder.BigEndian);
end;

function BytesToWords(
  const Data: TBytes;
  Offset, Count: Integer;
  Order: TByteOrder
): TArray<Word>;
begin
  CheckRange(Data, Offset, Int64(Count) * SizeOf(Word));
  CheckRoom(Count, SizeOf(Word) + SizeOf(Int64));
  Result := DecodeU16(Data, Offset, Count, Order = TByteOrder.BigEndian);
end;

procedure BytesToArray(
  const Data: TBytes;
  Offset: Integer;
  var Values: TArray<Word>;
  Index, Count: Integer;
  Order: TByteOrder
);
begin
  CheckRange(Data, Offset, Int64(Count) * SizeOf(Word));
  CheckElements(Length(Values), Index, Count);
  var Done := 0;
  while Done < Count do
  begin
    var N := ChunkSize(Count - Done);
    Place<Word>(
      DecodeU16(Data, Offset + Done * SizeOf(Word), N, Order = TByteOrder.BigEndian),
      Values,
      Index + Done
    );
    Inc(Done, N);
  end;
end;

function ArrayToBytes(const Values: TArray<Word>; Order: TByteOrder): TBytes;
begin
  CheckRoom(Length(Values), 2 * SizeOf(Word));
  Result := EncodeU16(Values, Order = TByteOrder.BigEndian);
end;

function ArrayToBytes(
  const Values: TArray<Word>;
  Index, Count: Integer;
  Order: TByteOrder
): TBytes;
begin
  CheckElements(Length(Values), Index, Count);
  CheckRoom(Count, 2 * SizeOf(Word) + SizeOf(Int64));
  Result := EncodeU16(Copy(Values, Index, Count), Order = TByteOrder.BigEndian);
end;

procedure ArrayToBytes(
  const Values: TArray<Word>;
  Index, Count: Integer;
  var Data: TBytes;
  Offset: Integer;
  Order: TByteOrder
);
begin
  CheckElements(Length(Values), Index, Count);
  CheckRange(Data, Offset, Int64(Count) * SizeOf(Word));
  var Done := 0;
  while Done < Count do
  begin
    var N := ChunkSize(Count - Done);
    var Part := EncodeU16(Copy(Values, Index + Done, N), Order = TByteOrder.BigEndian);
    BytesCopy(Data, Offset + Done * SizeOf(Word), Part, 0, Length(Part));
    Inc(Done, N);
  end;
end;

// Integer

function BytesToIntegers(const Data: TBytes; Order: TByteOrder): TArray<Integer>;
begin
  var Count := CountOf(Data, SizeOf(Integer));
  CheckRoom(Count, 2 * SizeOf(Integer));
  Result := DecodeI32(Data, 0, Count, Order = TByteOrder.BigEndian);
end;

function BytesToIntegers(
  const Data: TBytes;
  Offset, Count: Integer;
  Order: TByteOrder
): TArray<Integer>;
begin
  CheckRange(Data, Offset, Int64(Count) * SizeOf(Integer));
  CheckRoom(Count, 2 * SizeOf(Integer));
  Result := DecodeI32(Data, Offset, Count, Order = TByteOrder.BigEndian);
end;

procedure BytesToArray(
  const Data: TBytes;
  Offset: Integer;
  var Values: TArray<Integer>;
  Index, Count: Integer;
  Order: TByteOrder
);
begin
  CheckRange(Data, Offset, Int64(Count) * SizeOf(Integer));
  CheckElements(Length(Values), Index, Count);
  var Done := 0;
  while Done < Count do
  begin
    var N := ChunkSize(Count - Done);
    Place<Integer>(
      DecodeI32(Data, Offset + Done * SizeOf(Integer), N, Order = TByteOrder.BigEndian),
      Values,
      Index + Done
    );
    Inc(Done, N);
  end;
end;

function ArrayToBytes(const Values: TArray<Integer>; Order: TByteOrder): TBytes;
begin
  CheckRoom(Length(Values), 2 * SizeOf(Integer));
  Result := EncodeI32(Values, Order = TByteOrder.BigEndian);
end;

function ArrayToBytes(
  const Values: TArray<Integer>;
  Index, Count: Integer;
  Order: TByteOrder
): TBytes;
begin
  CheckElements(Length(Values), Index, Count);
  CheckRoom(Count, 3 * SizeOf(Integer));
  Result := EncodeI32(Copy(Values, Index, Count), Order = TByteOrder.BigEndian);
end;

procedure ArrayToBytes(
  const Values: TArray<Integer>;
  Index, Count: Integer;
  var Data: TBytes;
  Offset: Integer;
  Order: TByteOrder
);
begin
  CheckElements(Length(Values), Index, Count);
  CheckRange(Data, Offset, Int64(Count) * SizeOf(Integer));
  var Done := 0;
  while Done < Count do
  begin
    var N := ChunkSize(Count - Done);
    var Part := EncodeI32(Copy(Values, Index + Done, N), Order = TByteOrder.BigEndian);
    BytesCopy(Data, Offset + Done * SizeOf(Integer), Part, 0, Length(Part));
    Inc(Done, N);
  end;
end;

// Cardinal

function BytesToCardinals(const Data: TBytes; Order: TByteOrder): TArray<Cardinal>;
begin
  var Count := CountOf(Data, SizeOf(Cardinal));
  CheckRoom(Count, 2 * SizeOf(Cardinal));
  Result := DecodeU32(Data, 0, Count, Order = TByteOrder.BigEndian);
end;

function BytesToCardinals(
  const Data: TBytes;
  Offset, Count: Integer;
  Order: TByteOrder
): TArray<Cardinal>;
begin
  CheckRange(Data, Offset, Int64(Count) * SizeOf(Cardinal));
  CheckRoom(Count, 2 * SizeOf(Cardinal));
  Result := DecodeU32(Data, Offset, Count, Order = TByteOrder.BigEndian);
end;

procedure BytesToArray(
  const Data: TBytes;
  Offset: Integer;
  var Values: TArray<Cardinal>;
  Index, Count: Integer;
  Order: TByteOrder
);
begin
  CheckRange(Data, Offset, Int64(Count) * SizeOf(Cardinal));
  CheckElements(Length(Values), Index, Count);
  var Done := 0;
  while Done < Count do
  begin
    var N := ChunkSize(Count - Done);
    Place<Cardinal>(
      DecodeU32(Data, Offset + Done * SizeOf(Cardinal), N, Order = TByteOrder.BigEndian),
      Values,
      Index + Done
    );
    Inc(Done, N);
  end;
end;

function ArrayToBytes(const Values: TArray<Cardinal>; Order: TByteOrder): TBytes;
begin
  CheckRoom(Length(Values), 2 * SizeOf(Cardinal));
  Result := EncodeU32(Values, Order = TByteOrder.BigEndian);
end;

function ArrayToBytes(
  const Values: TArray<Cardinal>;
  Index, Count: Integer;
  Order: TByteOrder
): TBytes;
begin
  CheckElements(Length(Values), Index, Count);
  CheckRoom(Count, 3 * SizeOf(Cardinal));
  Result := EncodeU32(Copy(Values, Index, Count), Order = TByteOrder.BigEndian);
end;

procedure ArrayToBytes(
  const Values: TArray<Cardinal>;
  Index, Count: Integer;
  var Data: TBytes;
  Offset: Integer;
  Order: TByteOrder
);
begin
  CheckElements(Length(Values), Index, Count);
  CheckRange(Data, Offset, Int64(Count) * SizeOf(Cardinal));
  var Done := 0;
  while Done < Count do
  begin
    var N := ChunkSize(Count - Done);
    var Part := EncodeU32(Copy(Values, Index + Done, N), Order = TByteOrder.BigEndian);
    BytesCopy(Data, Offset + Done * SizeOf(Cardinal), Part, 0, Length(Part));
    Inc(Done, N);
  end;
end;

// Int64

function BytesToInt64s(const Data: TBytes; Order: TByteOrder): TArray<Int64>;
begin
  var Count := CountOf(Data, SizeOf(Int64));
  CheckRoom(Count, SizeOf(Int64) + SizeOf(Int64));
  Result := DecodeI64(Data, 0, Count, Order = TByteOrder.BigEndian);
end;

function BytesToInt64s(
  const Data: TBytes;
  Offset, Count: Integer;
  Order: TByteOrder
): TArray<Int64>;
begin
  CheckRange(Data, Offset, Int64(Count) * SizeOf(Int64));
  CheckRoom(Count, SizeOf(Int64) + SizeOf(Int64));
  Result := DecodeI64(Data, Offset, Count, Order = TByteOrder.BigEndian);
end;

procedure BytesToArray(
  const Data: TBytes;
  Offset: Integer;
  var Values: TArray<Int64>;
  Index, Count: Integer;
  Order: TByteOrder
);
begin
  CheckRange(Data, Offset, Int64(Count) * SizeOf(Int64));
  CheckElements(Length(Values), Index, Count);
  var Done := 0;
  while Done < Count do
  begin
    var N := ChunkSize(Count - Done);
    Place<Int64>(
      DecodeI64(Data, Offset + Done * SizeOf(Int64), N, Order = TByteOrder.BigEndian),
      Values,
      Index + Done
    );
    Inc(Done, N);
  end;
end;

function ArrayToBytes(const Values: TArray<Int64>; Order: TByteOrder): TBytes;
begin
  CheckRoom(Length(Values), 2 * SizeOf(Int64));
  Result := EncodeI64(Values, Order = TByteOrder.BigEndian);
end;

function ArrayToBytes(
  const Values: TArray<Int64>;
  Index, Count: Integer;
  Order: TByteOrder
): TBytes;
begin
  CheckElements(Length(Values), Index, Count);
  CheckRoom(Count, 2 * SizeOf(Int64) + SizeOf(Int64));
  Result := EncodeI64(Copy(Values, Index, Count), Order = TByteOrder.BigEndian);
end;

procedure ArrayToBytes(
  const Values: TArray<Int64>;
  Index, Count: Integer;
  var Data: TBytes;
  Offset: Integer;
  Order: TByteOrder
);
begin
  CheckElements(Length(Values), Index, Count);
  CheckRange(Data, Offset, Int64(Count) * SizeOf(Int64));
  var Done := 0;
  while Done < Count do
  begin
    var N := ChunkSize(Count - Done);
    var Part := EncodeI64(Copy(Values, Index + Done, N), Order = TByteOrder.BigEndian);
    BytesCopy(Data, Offset + Done * SizeOf(Int64), Part, 0, Length(Part));
    Inc(Done, N);
  end;
end;

// UInt64

function BytesToUInt64s(const Data: TBytes; Order: TByteOrder): TArray<UInt64>;
begin
  var Count := CountOf(Data, SizeOf(UInt64));
  CheckRoom(Count, SizeOf(UInt64) + SizeOf(Int64));
  Result := DecodeU64(Data, 0, Count, Order = TByteOrder.BigEndian);
end;

function BytesToUInt64s(
  const Data: TBytes;
  Offset, Count: Integer;
  Order: TByteOrder
): TArray<UInt64>;
begin
  CheckRange(Data, Offset, Int64(Count) * SizeOf(UInt64));
  CheckRoom(Count, SizeOf(UInt64) + SizeOf(Int64));
  Result := DecodeU64(Data, Offset, Count, Order = TByteOrder.BigEndian);
end;

procedure BytesToArray(
  const Data: TBytes;
  Offset: Integer;
  var Values: TArray<UInt64>;
  Index, Count: Integer;
  Order: TByteOrder
);
begin
  CheckRange(Data, Offset, Int64(Count) * SizeOf(UInt64));
  CheckElements(Length(Values), Index, Count);
  var Done := 0;
  while Done < Count do
  begin
    var N := ChunkSize(Count - Done);
    Place<UInt64>(
      DecodeU64(Data, Offset + Done * SizeOf(UInt64), N, Order = TByteOrder.BigEndian),
      Values,
      Index + Done
    );
    Inc(Done, N);
  end;
end;

function ArrayToBytes(const Values: TArray<UInt64>; Order: TByteOrder): TBytes;
begin
  CheckRoom(Length(Values), 2 * SizeOf(UInt64));
  Result := EncodeU64(Values, Order = TByteOrder.BigEndian);
end;

function ArrayToBytes(
  const Values: TArray<UInt64>;
  Index, Count: Integer;
  Order: TByteOrder
): TBytes;
begin
  CheckElements(Length(Values), Index, Count);
  CheckRoom(Count, 2 * SizeOf(UInt64) + SizeOf(Int64));
  Result := EncodeU64(Copy(Values, Index, Count), Order = TByteOrder.BigEndian);
end;

procedure ArrayToBytes(
  const Values: TArray<UInt64>;
  Index, Count: Integer;
  var Data: TBytes;
  Offset: Integer;
  Order: TByteOrder
);
begin
  CheckElements(Length(Values), Index, Count);
  CheckRange(Data, Offset, Int64(Count) * SizeOf(UInt64));
  var Done := 0;
  while Done < Count do
  begin
    var N := ChunkSize(Count - Done);
    var Part := EncodeU64(Copy(Values, Index + Done, N), Order = TByteOrder.BigEndian);
    BytesCopy(Data, Offset + Done * SizeOf(UInt64), Part, 0, Length(Part));
    Inc(Done, N);
  end;
end;

// Single

function BytesToSingles(const Data: TBytes; Order: TByteOrder): TArray<Single>;
begin
  var Count := CountOf(Data, SizeOf(Single));
  CheckRoom(Count, 2 * SizeOf(Single));
  Result := DecodeF32(Data, 0, Count, Order = TByteOrder.BigEndian);
end;

function BytesToSingles(
  const Data: TBytes;
  Offset, Count: Integer;
  Order: TByteOrder
): TArray<Single>;
begin
  CheckRange(Data, Offset, Int64(Count) * SizeOf(Single));
  CheckRoom(Count, 2 * SizeOf(Single));
  Result := DecodeF32(Data, Offset, Count, Order = TByteOrder.BigEndian);
end;

procedure BytesToArray(
  const Data: TBytes;
  Offset: Integer;
  var Values: TArray<Single>;
  Index, Count: Integer;
  Order: TByteOrder
);
begin
  CheckRange(Data, Offset, Int64(Count) * SizeOf(Single));
  CheckElements(Length(Values), Index, Count);
  var Done := 0;
  while Done < Count do
  begin
    var N := ChunkSize(Count - Done);
    Place<Single>(
      DecodeF32(Data, Offset + Done * SizeOf(Single), N, Order = TByteOrder.BigEndian),
      Values,
      Index + Done
    );
    Inc(Done, N);
  end;
end;

function ArrayToBytes(const Values: TArray<Single>; Order: TByteOrder): TBytes;
begin
  CheckRoom(Length(Values), 2 * SizeOf(Single));
  Result := EncodeF32(Values, Order = TByteOrder.BigEndian);
end;

function ArrayToBytes(
  const Values: TArray<Single>;
  Index, Count: Integer;
  Order: TByteOrder
): TBytes;
begin
  CheckElements(Length(Values), Index, Count);
  CheckRoom(Count, 3 * SizeOf(Single));
  Result := EncodeF32(Copy(Values, Index, Count), Order = TByteOrder.BigEndian);
end;

procedure ArrayToBytes(
  const Values: TArray<Single>;
  Index, Count: Integer;
  var Data: TBytes;
  Offset: Integer;
  Order: TByteOrder
);
begin
  CheckElements(Length(Values), Index, Count);
  CheckRange(Data, Offset, Int64(Count) * SizeOf(Single));
  var Done := 0;
  while Done < Count do
  begin
    var N := ChunkSize(Count - Done);
    var Part := EncodeF32(Copy(Values, Index + Done, N), Order = TByteOrder.BigEndian);
    BytesCopy(Data, Offset + Done * SizeOf(Single), Part, 0, Length(Part));
    Inc(Done, N);
  end;
end;

// Double

function BytesToDoubles(const Data: TBytes; Order: TByteOrder): TArray<Double>;
begin
  var Count := CountOf(Data, SizeOf(Double));
  CheckRoom(Count, SizeOf(Double) + SizeOf(Int64));
  Result := DecodeF64(Data, 0, Count, Order = TByteOrder.BigEndian);
end;

function BytesToDoubles(
  const Data: TBytes;
  Offset, Count: Integer;
  Order: TByteOrder
): TArray<Double>;
begin
  CheckRange(Data, Offset, Int64(Count) * SizeOf(Double));
  CheckRoom(Count, SizeOf(Double) + SizeOf(Int64));
  Result := DecodeF64(Data, Offset, Count, Order = TByteOrder.BigEndian);
end;

procedure BytesToArray(
  const Data: TBytes;
  Offset: Integer;
  var Values: TArray<Double>;
  Index, Count: Integer;
  Order: TByteOrder
);
begin
  CheckRange(Data, Offset, Int64(Count) * SizeOf(Double));
  CheckElements(Length(Values), Index, Count);
  var Done := 0;
  while Done < Count do
  begin
    var N := ChunkSize(Count - Done);
    Place<Double>(
      DecodeF64(Data, Offset + Done * SizeOf(Double), N, Order = TByteOrder.BigEndian),
      Values,
      Index + Done
    );
    Inc(Done, N);
  end;
end;

function ArrayToBytes(const Values: TArray<Double>; Order: TByteOrder): TBytes;
begin
  CheckRoom(Length(Values), 2 * SizeOf(Double));
  Result := EncodeF64(Values, Order = TByteOrder.BigEndian);
end;

function ArrayToBytes(
  const Values: TArray<Double>;
  Index, Count: Integer;
  Order: TByteOrder
): TBytes;
begin
  CheckElements(Length(Values), Index, Count);
  CheckRoom(Count, 2 * SizeOf(Double) + SizeOf(Int64));
  Result := EncodeF64(Copy(Values, Index, Count), Order = TByteOrder.BigEndian);
end;

procedure ArrayToBytes(
  const Values: TArray<Double>;
  Index, Count: Integer;
  var Data: TBytes;
  Offset: Integer;
  Order: TByteOrder
);
begin
  CheckElements(Length(Values), Index, Count);
  CheckRange(Data, Offset, Int64(Count) * SizeOf(Double));
  var Done := 0;
  while Done < Count do
  begin
    var N := ChunkSize(Count - Done);
    var Part := EncodeF64(Copy(Values, Index + Done, N), Order = TByteOrder.BigEndian);
    BytesCopy(Data, Offset + Done * SizeOf(Double), Part, 0, Length(Part));
    Inc(Done, N);
  end;
end;

// One value

function ReadWord(const Data: TBytes; Offset: Integer; Order: TByteOrder): Word;
begin
  CheckRange(Data, Offset, SizeOf(Word));
  if Order = TByteOrder.LittleEndian then
    Result := Data[Offset] or Data[Offset + 1] shl 8
  else
    Result := Data[Offset] shl 8 or Data[Offset + 1];
end;

function ReadCardinal(const Data: TBytes; Offset: Integer; Order: TByteOrder): Cardinal;
begin
  CheckRange(Data, Offset, SizeOf(Cardinal));
  if Order = TByteOrder.LittleEndian then
    Result :=
        Cardinal(Data[Offset]) or Cardinal(Data[Offset + 1]) shl 8 or
        Cardinal(Data[Offset + 2]) shl 16 or Cardinal(Data[Offset + 3]) shl 24
  else
    Result :=
        Cardinal(Data[Offset]) shl 24 or Cardinal(Data[Offset + 1]) shl 16 or
        Cardinal(Data[Offset + 2]) shl 8 or Cardinal(Data[Offset + 3]);
end;

function ReadInteger(const Data: TBytes; Offset: Integer; Order: TByteOrder): Integer;
begin
  Result := Integer.Truncate(ReadCardinal(Data, Offset, Order));
end;

function ReadUInt64(const Data: TBytes; Offset: Integer; Order: TByteOrder): UInt64;
begin
  CheckRange(Data, Offset, SizeOf(UInt64));
  var First: UInt64 := ReadCardinal(Data, Offset, Order);
  var Second: UInt64 := ReadCardinal(Data, Offset + SizeOf(Cardinal), Order);
  if Order = TByteOrder.LittleEndian then
    Result := Second shl 32 or First
  else
    Result := First shl 32 or Second;
end;

function ReadInt64(const Data: TBytes; Offset: Integer; Order: TByteOrder): Int64;
begin
  Result := Int64.Truncate(ReadUInt64(Data, Offset, Order));
end;

function ReadSingle(const Data: TBytes; Offset: Integer; Order: TByteOrder): Single;
begin
  Result := Single.FromBits(ReadCardinal(Data, Offset, Order));
end;

function ReadDouble(const Data: TBytes; Offset: Integer; Order: TByteOrder): Double;
begin
  Result := Double.FromBits(ReadUInt64(Data, Offset, Order));
end;

procedure WriteWord(var Data: TBytes; Offset: Integer; Value: Word; Order: TByteOrder);
begin
  CheckRange(Data, Offset, SizeOf(Word));
  if Order = TByteOrder.LittleEndian then
  begin
    Data[Offset] := Value and $FF;
    Data[Offset + 1] := Value shr 8;
  end
  else
  begin
    Data[Offset] := Value shr 8;
    Data[Offset + 1] := Value and $FF;
  end;
end;

procedure WriteCardinal(var Data: TBytes; Offset: Integer; Value: Cardinal; Order: TByteOrder);
begin
  CheckRange(Data, Offset, SizeOf(Cardinal));
  if Order = TByteOrder.LittleEndian then
  begin
    Data[Offset] := Value and $FF;
    Data[Offset + 1] := Value shr 8 and $FF;
    Data[Offset + 2] := Value shr 16 and $FF;
    Data[Offset + 3] := Value shr 24;
  end
  else
  begin
    Data[Offset] := Value shr 24;
    Data[Offset + 1] := Value shr 16 and $FF;
    Data[Offset + 2] := Value shr 8 and $FF;
    Data[Offset + 3] := Value and $FF;
  end;
end;

procedure WriteInteger(var Data: TBytes; Offset: Integer; Value: Integer; Order: TByteOrder);
begin
  WriteCardinal(Data, Offset, Cardinal.Truncate(Value), Order);
end;

procedure WriteUInt64(var Data: TBytes; Offset: Integer; Value: UInt64; Order: TByteOrder);
begin
  CheckRange(Data, Offset, SizeOf(UInt64));
  var Low := Cardinal.Truncate(Value);
  var High := Cardinal.Truncate(Value shr 32);
  if Order = TByteOrder.LittleEndian then
  begin
    WriteCardinal(Data, Offset, Low, Order);
    WriteCardinal(Data, Offset + SizeOf(Cardinal), High, Order);
  end
  else
  begin
    WriteCardinal(Data, Offset, High, Order);
    WriteCardinal(Data, Offset + SizeOf(Cardinal), Low, Order);
  end;
end;

procedure WriteInt64(var Data: TBytes; Offset: Integer; Value: Int64; Order: TByteOrder);
begin
  WriteUInt64(Data, Offset, UInt64.Truncate(Value), Order);
end;

procedure WriteSingle(var Data: TBytes; Offset: Integer; Value: Single; Order: TByteOrder);
begin
  WriteCardinal(Data, Offset, Value.ToBits, Order);
end;

procedure WriteDouble(var Data: TBytes; Offset: Integer; Value: Double; Order: TByteOrder);
begin
  WriteUInt64(Data, Offset, Value.ToBits, Order);
end;
