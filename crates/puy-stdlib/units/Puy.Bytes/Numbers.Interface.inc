type
  // The order of the bytes of a number: the lowest first or the highest first.
  TByteOrder = (LittleEndian, BigEndian);

// The numbers that the bytes hold one after another, as a new array. The first form takes all of
// Data (EArgumentException if its length is not a multiple of the size of a number); the second
// takes Count numbers (not bytes) from the byte Offset.
function BytesToWords(
  const Data: TBytes;
  Order: TByteOrder = TByteOrder.LittleEndian
): TArray<Word>; overload;
function BytesToWords(
  const Data: TBytes;
  Offset, Count: Integer;
  Order: TByteOrder = TByteOrder.LittleEndian
): TArray<Word>; overload;
function BytesToIntegers(
  const Data: TBytes;
  Order: TByteOrder = TByteOrder.LittleEndian
): TArray<Integer>; overload;
function BytesToIntegers(
  const Data: TBytes;
  Offset, Count: Integer;
  Order: TByteOrder = TByteOrder.LittleEndian
): TArray<Integer>; overload;
function BytesToCardinals(
  const Data: TBytes;
  Order: TByteOrder = TByteOrder.LittleEndian
): TArray<Cardinal>; overload;
function BytesToCardinals(
  const Data: TBytes;
  Offset, Count: Integer;
  Order: TByteOrder = TByteOrder.LittleEndian
): TArray<Cardinal>; overload;
function BytesToInt64s(
  const Data: TBytes;
  Order: TByteOrder = TByteOrder.LittleEndian
): TArray<Int64>; overload;
function BytesToInt64s(
  const Data: TBytes;
  Offset, Count: Integer;
  Order: TByteOrder = TByteOrder.LittleEndian
): TArray<Int64>; overload;
function BytesToUInt64s(
  const Data: TBytes;
  Order: TByteOrder = TByteOrder.LittleEndian
): TArray<UInt64>; overload;
function BytesToUInt64s(
  const Data: TBytes;
  Offset, Count: Integer;
  Order: TByteOrder = TByteOrder.LittleEndian
): TArray<UInt64>; overload;
function BytesToSingles(
  const Data: TBytes;
  Order: TByteOrder = TByteOrder.LittleEndian
): TArray<Single>; overload;
function BytesToSingles(
  const Data: TBytes;
  Offset, Count: Integer;
  Order: TByteOrder = TByteOrder.LittleEndian
): TArray<Single>; overload;
function BytesToDoubles(
  const Data: TBytes;
  Order: TByteOrder = TByteOrder.LittleEndian
): TArray<Double>; overload;
function BytesToDoubles(
  const Data: TBytes;
  Offset, Count: Integer;
  Order: TByteOrder = TByteOrder.LittleEndian
): TArray<Double>; overload;

// Writes Count numbers read from the byte Offset of Data into Values, from Values[Index]. Nothing
// is written if a range is out of its array.
procedure BytesToArray(
  const Data: TBytes;
  Offset: Integer;
  var Values: TArray<Word>;
  Index, Count: Integer;
  Order: TByteOrder = TByteOrder.LittleEndian
); overload;
procedure BytesToArray(
  const Data: TBytes;
  Offset: Integer;
  var Values: TArray<Integer>;
  Index, Count: Integer;
  Order: TByteOrder = TByteOrder.LittleEndian
); overload;
procedure BytesToArray(
  const Data: TBytes;
  Offset: Integer;
  var Values: TArray<Cardinal>;
  Index, Count: Integer;
  Order: TByteOrder = TByteOrder.LittleEndian
); overload;
procedure BytesToArray(
  const Data: TBytes;
  Offset: Integer;
  var Values: TArray<Int64>;
  Index, Count: Integer;
  Order: TByteOrder = TByteOrder.LittleEndian
); overload;
procedure BytesToArray(
  const Data: TBytes;
  Offset: Integer;
  var Values: TArray<UInt64>;
  Index, Count: Integer;
  Order: TByteOrder = TByteOrder.LittleEndian
); overload;
procedure BytesToArray(
  const Data: TBytes;
  Offset: Integer;
  var Values: TArray<Single>;
  Index, Count: Integer;
  Order: TByteOrder = TByteOrder.LittleEndian
); overload;
procedure BytesToArray(
  const Data: TBytes;
  Offset: Integer;
  var Values: TArray<Double>;
  Index, Count: Integer;
  Order: TByteOrder = TByteOrder.LittleEndian
); overload;

// The bytes of the numbers: of all of Values, or of Count of them from Values[Index]. With Data,
// they are written into it from the byte Offset instead of a new array; nothing is written if a
// range is out of its array.
function ArrayToBytes(
  const Values: TArray<Word>;
  Order: TByteOrder = TByteOrder.LittleEndian
): TBytes; overload;
function ArrayToBytes(
  const Values: TArray<Word>;
  Index, Count: Integer;
  Order: TByteOrder = TByteOrder.LittleEndian
): TBytes; overload;
procedure ArrayToBytes(
  const Values: TArray<Word>;
  Index, Count: Integer;
  var Data: TBytes;
  Offset: Integer;
  Order: TByteOrder = TByteOrder.LittleEndian
); overload;
function ArrayToBytes(
  const Values: TArray<Integer>;
  Order: TByteOrder = TByteOrder.LittleEndian
): TBytes; overload;
function ArrayToBytes(
  const Values: TArray<Integer>;
  Index, Count: Integer;
  Order: TByteOrder = TByteOrder.LittleEndian
): TBytes; overload;
procedure ArrayToBytes(
  const Values: TArray<Integer>;
  Index, Count: Integer;
  var Data: TBytes;
  Offset: Integer;
  Order: TByteOrder = TByteOrder.LittleEndian
); overload;
function ArrayToBytes(
  const Values: TArray<Cardinal>;
  Order: TByteOrder = TByteOrder.LittleEndian
): TBytes; overload;
function ArrayToBytes(
  const Values: TArray<Cardinal>;
  Index, Count: Integer;
  Order: TByteOrder = TByteOrder.LittleEndian
): TBytes; overload;
procedure ArrayToBytes(
  const Values: TArray<Cardinal>;
  Index, Count: Integer;
  var Data: TBytes;
  Offset: Integer;
  Order: TByteOrder = TByteOrder.LittleEndian
); overload;
function ArrayToBytes(
  const Values: TArray<Int64>;
  Order: TByteOrder = TByteOrder.LittleEndian
): TBytes; overload;
function ArrayToBytes(
  const Values: TArray<Int64>;
  Index, Count: Integer;
  Order: TByteOrder = TByteOrder.LittleEndian
): TBytes; overload;
procedure ArrayToBytes(
  const Values: TArray<Int64>;
  Index, Count: Integer;
  var Data: TBytes;
  Offset: Integer;
  Order: TByteOrder = TByteOrder.LittleEndian
); overload;
function ArrayToBytes(
  const Values: TArray<UInt64>;
  Order: TByteOrder = TByteOrder.LittleEndian
): TBytes; overload;
function ArrayToBytes(
  const Values: TArray<UInt64>;
  Index, Count: Integer;
  Order: TByteOrder = TByteOrder.LittleEndian
): TBytes; overload;
procedure ArrayToBytes(
  const Values: TArray<UInt64>;
  Index, Count: Integer;
  var Data: TBytes;
  Offset: Integer;
  Order: TByteOrder = TByteOrder.LittleEndian
); overload;
function ArrayToBytes(
  const Values: TArray<Single>;
  Order: TByteOrder = TByteOrder.LittleEndian
): TBytes; overload;
function ArrayToBytes(
  const Values: TArray<Single>;
  Index, Count: Integer;
  Order: TByteOrder = TByteOrder.LittleEndian
): TBytes; overload;
procedure ArrayToBytes(
  const Values: TArray<Single>;
  Index, Count: Integer;
  var Data: TBytes;
  Offset: Integer;
  Order: TByteOrder = TByteOrder.LittleEndian
); overload;
function ArrayToBytes(
  const Values: TArray<Double>;
  Order: TByteOrder = TByteOrder.LittleEndian
): TBytes; overload;
function ArrayToBytes(
  const Values: TArray<Double>;
  Index, Count: Integer;
  Order: TByteOrder = TByteOrder.LittleEndian
): TBytes; overload;
procedure ArrayToBytes(
  const Values: TArray<Double>;
  Index, Count: Integer;
  var Data: TBytes;
  Offset: Integer;
  Order: TByteOrder = TByteOrder.LittleEndian
); overload;

// The number whose bytes start at Offset.
function ReadWord(
  const Data: TBytes;
  Offset: Integer;
  Order: TByteOrder = TByteOrder.LittleEndian
): Word;
function ReadInteger(
  const Data: TBytes;
  Offset: Integer;
  Order: TByteOrder = TByteOrder.LittleEndian
): Integer;
function ReadCardinal(
  const Data: TBytes;
  Offset: Integer;
  Order: TByteOrder = TByteOrder.LittleEndian
): Cardinal;
function ReadInt64(
  const Data: TBytes;
  Offset: Integer;
  Order: TByteOrder = TByteOrder.LittleEndian
): Int64;
function ReadUInt64(
  const Data: TBytes;
  Offset: Integer;
  Order: TByteOrder = TByteOrder.LittleEndian
): UInt64;
function ReadSingle(
  const Data: TBytes;
  Offset: Integer;
  Order: TByteOrder = TByteOrder.LittleEndian
): Single;
function ReadDouble(
  const Data: TBytes;
  Offset: Integer;
  Order: TByteOrder = TByteOrder.LittleEndian
): Double;

// Writes the bytes of Value into Data from Offset.
procedure WriteWord(
  var Data: TBytes;
  Offset: Integer;
  Value: Word;
  Order: TByteOrder = TByteOrder.LittleEndian
);
procedure WriteInteger(
  var Data: TBytes;
  Offset: Integer;
  Value: Integer;
  Order: TByteOrder = TByteOrder.LittleEndian
);
procedure WriteCardinal(
  var Data: TBytes;
  Offset: Integer;
  Value: Cardinal;
  Order: TByteOrder = TByteOrder.LittleEndian
);
procedure WriteInt64(
  var Data: TBytes;
  Offset: Integer;
  Value: Int64;
  Order: TByteOrder = TByteOrder.LittleEndian
);
procedure WriteUInt64(
  var Data: TBytes;
  Offset: Integer;
  Value: UInt64;
  Order: TByteOrder = TByteOrder.LittleEndian
);
procedure WriteSingle(
  var Data: TBytes;
  Offset: Integer;
  Value: Single;
  Order: TByteOrder = TByteOrder.LittleEndian
);
procedure WriteDouble(
  var Data: TBytes;
  Offset: Integer;
  Value: Double;
  Order: TByteOrder = TByteOrder.LittleEndian
);
