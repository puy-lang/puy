unit Puy.Bytes;

// Comparing and searching bytes, and numbers in bytes (docs/spec/stdlib/Puy.Bytes/README.md). A
// function with offsets and counts works on a part of an array in place, so that the buffer of a
// read can be used without a copy. The checks of the ranges are here; the loops are in Rust
// (Puy.Bytes.Native).
//
// The time of a comparison tells how many bytes are the same: compare secrets (tokens, keys,
// tags) with TCrypto.SecureEquals of Puy.Crypto instead.

interface

uses
  System.SysUtils;

// Whether the bytes are the same. The second form compares Count bytes of A from AOffset with
// Count bytes of B from BOffset. ERangeError if a range is out of its array, as in every function
// here.
function BytesEqual(const A, B: TBytes): Boolean; overload;
function BytesEqual(
  const A: TBytes;
  AOffset: Integer;
  const B: TBytes;
  BOffset, Count: Integer
): Boolean; overload;

// -1, 0 or 1: the order by the first byte that differs (0..255); if there is none, the shorter
// one comes first.
function BytesCompare(const A, B: TBytes): Integer; overload;
function BytesCompare(
  const A: TBytes;
  AOffset, ACount: Integer;
  const B: TBytes;
  BOffset, BCount: Integer
): Integer; overload;

// The index in Data of the first Value, or -1 if there is none (also for an empty Value). With
// Offset, from there to the end of Data; with Count too, a Value that lies within the range.
function BytesIndexOf(const Data: TBytes; Value: Byte): Integer; overload;
function BytesIndexOf(const Data: TBytes; Value: Byte; Offset: Integer): Integer; overload;
function BytesIndexOf(const Data: TBytes; Value: Byte; Offset, Count: Integer): Integer; overload;
function BytesIndexOf(const Data, Value: TBytes): Integer; overload;
function BytesIndexOf(const Data, Value: TBytes; Offset: Integer): Integer; overload;
function BytesIndexOf(const Data, Value: TBytes; Offset, Count: Integer): Integer; overload;

// The index in Data of the last Value, or -1. Offset and Count are a range as in BytesIndexOf,
// not a place to search backward from.
function BytesLastIndexOf(const Data: TBytes; Value: Byte): Integer; overload;
function BytesLastIndexOf(
  const Data: TBytes;
  Value: Byte;
  Offset, Count: Integer
): Integer; overload;
function BytesLastIndexOf(const Data, Value: TBytes): Integer; overload;
function BytesLastIndexOf(const Data, Value: TBytes; Offset, Count: Integer): Integer; overload;

// Whether Data, or its range, starts or ends with the bytes (True if they are empty).
function BytesStartsWith(const Data, Prefix: TBytes): Boolean; overload;
function BytesStartsWith(const Data, Prefix: TBytes; Offset, Count: Integer): Boolean; overload;
function BytesEndsWith(const Data, Suffix: TBytes): Boolean; overload;
function BytesEndsWith(const Data, Suffix: TBytes; Offset, Count: Integer): Boolean; overload;

{$I Puy.Bytes/Numbers.Interface.inc}

implementation

uses
  Puy.Bytes.Native;

procedure CheckRange(const Data: TBytes; Offset: Integer; Count: Int64);
begin
  if (Offset < 0) or (Count < 0) or (Offset + Count > Length(Data)) then
    raise ERangeError.Create(
      'bytes ' + IntToStr(Offset) + '..' + IntToStr(Offset + Count - 1) +
          ' are out of an array of ' + IntToStr(Length(Data)) + ' bytes'
    );
end;

// The bytes of Data from Offset to its end
function RestFrom(const Data: TBytes; Offset: Integer): Integer;
begin
  CheckRange(Data, Offset, 0);
  Result := Length(Data) - Offset;
end;

function BytesEqual(const A, B: TBytes): Boolean;
begin
  Result := (Length(A) = Length(B)) and Equal(A, 0, B, 0, Length(A));
end;

function BytesEqual(
  const A: TBytes;
  AOffset: Integer;
  const B: TBytes;
  BOffset, Count: Integer
): Boolean;
begin
  CheckRange(A, AOffset, Count);
  CheckRange(B, BOffset, Count);
  Result := Equal(A, AOffset, B, BOffset, Count);
end;

function BytesCompare(const A, B: TBytes): Integer;
begin
  Result := Compare(A, 0, Length(A), B, 0, Length(B));
end;

function BytesCompare(
  const A: TBytes;
  AOffset, ACount: Integer;
  const B: TBytes;
  BOffset, BCount: Integer
): Integer;
begin
  CheckRange(A, AOffset, ACount);
  CheckRange(B, BOffset, BCount);
  Result := Compare(A, AOffset, ACount, B, BOffset, BCount);
end;

function BytesIndexOf(const Data: TBytes; Value: Byte): Integer;
begin
  Result := IndexOfByte(Data, Value, 0, Length(Data));
end;

function BytesIndexOf(const Data: TBytes; Value: Byte; Offset: Integer): Integer;
begin
  Result := IndexOfByte(Data, Value, Offset, RestFrom(Data, Offset));
end;

function BytesIndexOf(const Data: TBytes; Value: Byte; Offset, Count: Integer): Integer;
begin
  CheckRange(Data, Offset, Count);
  Result := IndexOfByte(Data, Value, Offset, Count);
end;

function BytesIndexOf(const Data, Value: TBytes): Integer;
begin
  Result := IndexOfBytes(Data, Value, 0, Length(Data));
end;

function BytesIndexOf(const Data, Value: TBytes; Offset: Integer): Integer;
begin
  Result := IndexOfBytes(Data, Value, Offset, RestFrom(Data, Offset));
end;

function BytesIndexOf(const Data, Value: TBytes; Offset, Count: Integer): Integer;
begin
  CheckRange(Data, Offset, Count);
  Result := IndexOfBytes(Data, Value, Offset, Count);
end;

function BytesLastIndexOf(const Data: TBytes; Value: Byte): Integer;
begin
  Result := LastIndexOfByte(Data, Value, 0, Length(Data));
end;

function BytesLastIndexOf(const Data: TBytes; Value: Byte; Offset, Count: Integer): Integer;
begin
  CheckRange(Data, Offset, Count);
  Result := LastIndexOfByte(Data, Value, Offset, Count);
end;

function BytesLastIndexOf(const Data, Value: TBytes): Integer;
begin
  Result := LastIndexOfBytes(Data, Value, 0, Length(Data));
end;

function BytesLastIndexOf(const Data, Value: TBytes; Offset, Count: Integer): Integer;
begin
  CheckRange(Data, Offset, Count);
  Result := LastIndexOfBytes(Data, Value, Offset, Count);
end;

function BytesStartsWith(const Data, Prefix: TBytes): Boolean;
begin
  Result := BytesStartsWith(Data, Prefix, 0, Length(Data));
end;

function BytesStartsWith(const Data, Prefix: TBytes; Offset, Count: Integer): Boolean;
begin
  CheckRange(Data, Offset, Count);
  var Size := Length(Prefix);
  Result := (Size <= Count) and Equal(Data, Offset, Prefix, 0, Size);
end;

function BytesEndsWith(const Data, Suffix: TBytes): Boolean;
begin
  Result := BytesEndsWith(Data, Suffix, 0, Length(Data));
end;

function BytesEndsWith(const Data, Suffix: TBytes; Offset, Count: Integer): Boolean;
begin
  CheckRange(Data, Offset, Count);
  var Size := Length(Suffix);
  Result := (Size <= Count) and Equal(Data, Offset + Count - Size, Suffix, 0, Size);
end;

{$I Puy.Bytes/Numbers.Implementation.inc}

end.
