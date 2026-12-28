// The non-cryptographic hashes (docs/spec/stdlib/System.Hash/README.md 4), written from the
// published descriptions of the algorithms, but for CRC-32, which System.ZLib.Native computes.
// They work in wrapping 32-bit arithmetic: the overflow and range checks are off for the rest of
// the unit.

{$Q-}
{$R-}

const
  FnvOffsetBasis = Cardinal($811C9DC5);
  FnvPrime = 16777619;

function RotL32(X: Cardinal; K: Integer): Cardinal; inline;
begin
  Result := Cardinal((X shl K) or (X shr (32 - K)));
end;

// The little-endian 32-bit word at Data[I..I+3]
function LoadLE32(const Data: TBytes; I: Integer): Cardinal; inline;
begin
  Result := Cardinal(Data[I]) or (Cardinal(Data[I + 1]) shl 8) or (Cardinal(Data[I + 2]) shl 16) or
      (Cardinal(Data[I + 3]) shl 24);
end;

function BigEndianBytes(X: Cardinal): TBytes;
begin
  SetLength(Result, 4);
  Result[0] := Byte(X shr 24);
  Result[1] := Byte(X shr 16);
  Result[2] := Byte(X shr 8);
  Result[3] := Byte(X);
end;

// lookup3's hash of bytes (hashlittle): 32-bit words a, b, c start from the golden constant plus
// the length and the initial value; each full 12-byte block (but the last) is added to them
// little-endian and mixed; the last 1..12 bytes are added the same way and the words are
// finally mixed, and c is the hash. No bytes at all give c unmixed.
function Lookup3(const Data: TBytes; Len: Integer; InitVal: Cardinal): Cardinal;
var
  A, B, C: Cardinal;
begin
  A := Cardinal($DEADBEEF) + Cardinal(Len) + InitVal;
  B := A;
  C := A;
  var I := 0;
  var N := Len;
  while N > 12 do
  begin
    A := A + LoadLE32(Data, I);
    B := B + LoadLE32(Data, I + 4);
    C := C + LoadLE32(Data, I + 8);
    // mix
    A := A - C;
    A := A xor RotL32(C, 4);
    C := C + B;
    B := B - A;
    B := B xor RotL32(A, 6);
    A := A + C;
    C := C - B;
    C := C xor RotL32(B, 8);
    B := B + A;
    A := A - C;
    A := A xor RotL32(C, 16);
    C := C + B;
    B := B - A;
    B := B xor RotL32(A, 19);
    A := A + C;
    C := C - B;
    C := C xor RotL32(B, 4);
    B := B + A;
    Inc(I, 12);
    Dec(N, 12);
  end;
  if N = 0 then
    Exit(C);
  for var J := 0 to N - 1 do
  begin
    var V := Cardinal(Data[I + J]) shl (8 * (J mod 4));
    case J div 4 of
      0: A := A + V;
      1: B := B + V;
    else
      C := C + V;
    end;
  end;
  // final
  C := C xor B;
  C := C - RotL32(B, 14);
  A := A xor C;
  A := A - RotL32(C, 11);
  B := B xor A;
  B := B - RotL32(A, 25);
  C := C xor B;
  C := C - RotL32(B, 16);
  A := A xor C;
  A := A - RotL32(C, 4);
  B := B xor A;
  B := B - RotL32(A, 14);
  C := C xor B;
  C := C - RotL32(B, 24);
  Result := C;
end;

// FNV-1a: for each byte, xor it into the hash, then multiply by the prime
function Fnv1a32(Hash: Cardinal; const Data: TBytes; Len: Integer): Cardinal;
begin
  Result := Hash;
  for var I := 0 to Len - 1 do
    Result := Cardinal((Result xor Data[I]) * FnvPrime);
end;

{ THashBobJenkins }

class function THashBobJenkins.Create: THashBobJenkins;
begin
  Result := Default(THashBobJenkins);
end;

procedure THashBobJenkins.Reset(AInitialValue: Integer);
begin
  FHash := Cardinal(AInitialValue);
end;

procedure THashBobJenkins.Update(const AData: TBytes);
begin
  FHash := Lookup3(AData, Length(AData), FHash);
end;

procedure THashBobJenkins.Update(const AData: TBytes; ALength: Integer);
begin
  CheckLength(AData, ALength);
  FHash := Lookup3(AData, ALength, FHash);
end;

procedure THashBobJenkins.Update(const Input: string);
begin
  Update(TEncoding.UTF8.GetBytes(Input));
end;

function THashBobJenkins.HashAsBytes: TBytes;
begin
  Result := BigEndianBytes(FHash);
end;

function THashBobJenkins.HashAsInteger: Integer;
begin
  Result := Integer(FHash);
end;

function THashBobJenkins.HashAsString: string;
begin
  Result := HexOf(HashAsBytes);
end;

class function THashBobJenkins.GetHashBytes(const AData: string): TBytes;
begin
  Result := BigEndianBytes(Cardinal(GetHashValue(AData)));
end;

class function THashBobJenkins.GetHashString(const AString: string): string;
begin
  Result := HexOf(GetHashBytes(AString));
end;

class function THashBobJenkins.GetHashValue(const AData: string): Integer;
begin
  var Data := TEncoding.UTF8.GetBytes(AData);
  Result := Integer(Lookup3(Data, Length(Data), 0));
end;

class function THashBobJenkins.GetHashValue(
  const AData: TBytes;
  ALength: Integer;
  AInitialValue: Integer
): Integer;
begin
  CheckLength(AData, ALength);
  Result := Integer(Lookup3(AData, ALength, Cardinal(AInitialValue)));
end;

{ THashFNV1a32 }

class function THashFNV1a32.Create: THashFNV1a32;
begin
  Result := Default(THashFNV1a32);
end;

procedure THashFNV1a32.Reset(AInitialValue: Cardinal);
begin
  FDelta := AInitialValue xor FnvOffsetBasis;
end;

procedure THashFNV1a32.Update(const AData: TBytes);
begin
  FDelta := Fnv1a32(FDelta xor FnvOffsetBasis, AData, Length(AData)) xor FnvOffsetBasis;
end;

procedure THashFNV1a32.Update(const AData: TBytes; ALength: Integer);
begin
  CheckLength(AData, ALength);
  FDelta := Fnv1a32(FDelta xor FnvOffsetBasis, AData, ALength) xor FnvOffsetBasis;
end;

procedure THashFNV1a32.Update(const Input: string);
begin
  Update(TEncoding.UTF8.GetBytes(Input));
end;

function THashFNV1a32.HashAsBytes: TBytes;
begin
  Result := BigEndianBytes(FDelta xor FnvOffsetBasis);
end;

function THashFNV1a32.HashAsInteger: Integer;
begin
  Result := Integer(FDelta xor FnvOffsetBasis);
end;

function THashFNV1a32.HashAsString: string;
begin
  Result := HexOf(HashAsBytes);
end;

class function THashFNV1a32.GetHashBytes(const AData: string): TBytes;
begin
  Result := BigEndianBytes(Cardinal(GetHashValue(AData)));
end;

class function THashFNV1a32.GetHashString(const AString: string): string;
begin
  Result := HexOf(GetHashBytes(AString));
end;

class function THashFNV1a32.GetHashValue(const AData: string): Integer;
begin
  var Data := TEncoding.UTF8.GetBytes(AData);
  Result := Integer(Fnv1a32(FnvOffsetBasis, Data, Length(Data)));
end;

class function THashFNV1a32.GetHashValue(const AData: TBytes; ALength: Integer): Integer;
begin
  CheckLength(AData, ALength);
  Result := Integer(Fnv1a32(FnvOffsetBasis, AData, ALength));
end;

{ THashCRC32 }

class function THashCRC32.Create: THashCRC32;
begin
  Result := Default(THashCRC32);
end;

procedure THashCRC32.Reset(AInitialValue: Cardinal);
begin
  FHash := AInitialValue;
end;

procedure THashCRC32.Update(const AData: TBytes);
begin
  FHash := UpdateCrc32(FHash, AData, 0, Length(AData));
end;

procedure THashCRC32.Update(const AData: TBytes; ALength: Integer);
begin
  CheckLength(AData, ALength);
  FHash := UpdateCrc32(FHash, AData, 0, ALength);
end;

procedure THashCRC32.Update(const AData: TBytes; AOffset, ALength: Integer);
begin
  CheckRange(AData, AOffset, ALength);
  FHash := UpdateCrc32(FHash, AData, AOffset, ALength);
end;

procedure THashCRC32.Update(const Input: string);
begin
  Update(TEncoding.UTF8.GetBytes(Input));
end;

function THashCRC32.HashAsBytes: TBytes;
begin
  Result := BigEndianBytes(FHash);
end;

function THashCRC32.HashAsCardinal: Cardinal;
begin
  Result := FHash;
end;

function THashCRC32.HashAsInteger: Integer;
begin
  Result := Integer(FHash);
end;

function THashCRC32.HashAsString: string;
begin
  Result := HexOf(HashAsBytes);
end;

class function THashCRC32.GetHashBytes(const AData: string): TBytes;
begin
  Result := BigEndianBytes(GetHashValue(AData));
end;

class function THashCRC32.GetHashString(const AString: string): string;
begin
  Result := HexOf(GetHashBytes(AString));
end;

class function THashCRC32.GetHashValue(const AData: string): Cardinal;
begin
  Result := GetHashValue(TEncoding.UTF8.GetBytes(AData));
end;

class function THashCRC32.GetHashValue(const AData: TBytes): Cardinal;
begin
  Result := UpdateCrc32(0, AData, 0, Length(AData));
end;

class function THashCRC32.GetHashValue(const AData: TBytes; ALength: Integer): Cardinal;
begin
  CheckLength(AData, ALength);
  Result := UpdateCrc32(0, AData, 0, ALength);
end;

class function THashCRC32.GetHashValue(const AData: TBytes; AOffset, ALength: Integer): Cardinal;
begin
  CheckRange(AData, AOffset, ALength);
  Result := UpdateCrc32(0, AData, AOffset, ALength);
end;
