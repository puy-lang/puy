// ===== TGUID (docs/spec/stdlib/System/TGUID.md) =====

// The value of the hexadecimal digit C, or -1 when C is not one.
function GuidHexDigit(C: Char): Integer;
begin
  case C of
    '0'..'9': Result := Ord(C) - Ord('0');
    'A'..'F': Result := Ord(C) - Ord('A') + 10;
    'a'..'f': Result := Ord(C) - Ord('a') + 10;
  else
    Result := -1;
  end;
end;

// The number written by the Count hexadecimal digits of S from Index, or False when one is not a
// digit.
function GuidHex(const S: string; Index, Count: Integer; out Value: UInt64): Boolean;
begin
  Value := 0;
  for var I := Index to Index + Count - 1 do
  begin
    var D := GuidHexDigit(S[I]);
    if D < 0 then
      Exit(False);
    Value := Value * 16 + UInt64(D);
  end;
  Result := True;
end;

// The GUID written as {XXXXXXXX-XXXX-XXXX-XXXX-XXXXXXXXXXXX} (X a hexadecimal digit of either
// case), or False with an empty GUID for any other text.
class function TGUID.TryParse(const S: string; out Value: TGUID): Boolean;
var
  N: UInt64;
begin
  Value := Default(TGUID);
  if (Length(S) <> 38) or (S[1] <> '{') or (S[38] <> '}') or (S[10] <> '-') or (S[15] <> '-') or
      (S[20] <> '-') or (S[25] <> '-') then
    Exit(False);
  var R := Default(TGUID);
  if not GuidHex(S, 2, 8, N) then
    Exit(False);
  R.D1 := Cardinal(N);
  if not GuidHex(S, 11, 4, N) then
    Exit(False);
  R.D2 := Word(N);
  if not GuidHex(S, 16, 4, N) then
    Exit(False);
  R.D3 := Word(N);
  for var I := 0 to 7 do
  begin
    // The first 2 bytes before the last dash, the other 6 after it
    var At := 21 + 2 * I;
    if I >= 2 then
      At := 22 + 2 * I;
    if not GuidHex(S, At, 2, N) then
      Exit(False);
    R.D4[I] := Byte(N);
  end;
  Value := R;
  Result := True;
end;

// A number of Count bytes of B from Index, the first byte the most significant when BigEndian,
// else the least.
function GuidBytesValue(const B: TArray<Byte>; Index, Count: Integer; BigEndian: Boolean): Cardinal;
begin
  Result := 0;
  for var I := 0 to Count - 1 do
    if BigEndian then
      Result := Result shl 8 or B[Index + I]
    else
      Result := Result or Cardinal(B[Index + I]) shl (8 * I);
end;

// Writes the Count low bytes of V to B from Index, the most significant first when BigEndian.
procedure GuidPutBytes(var B: TArray<Byte>; Index, Count: Integer; V: Cardinal; BigEndian: Boolean);
begin
  for var I := 0 to Count - 1 do
    if BigEndian then
      B[Index + Count - 1 - I] := (V shr (8 * I)) and $FF
    else
      B[Index + I] := (V shr (8 * I)) and $FF;
end;

class function TGUID.Create(const S: string): TGUID;
begin
  if not TGUID.TryParse(S, Result) then
    raise EConvertError.Create('''' + S + ''' is not a valid GUID');
end;

class function TGUID.Create(const B: TArray<Byte>): TGUID;
begin
  Result := TGUID.Create(B, False);
end;

class function TGUID.Create(const B: TArray<Byte>; BigEndian: Boolean): TGUID;
begin
  if Length(B) <> 16 then
    raise EArgumentException.Create('a GUID takes 16 bytes, found ' + IntToStr(Length(B)));
  Result := Default(TGUID);
  Result.D1 := GuidBytesValue(B, 0, 4, BigEndian);
  Result.D2 := Word(GuidBytesValue(B, 4, 2, BigEndian));
  Result.D3 := Word(GuidBytesValue(B, 6, 2, BigEndian));
  for var I := 0 to 7 do
    Result.D4[I] := B[8 + I];
end;

class function TGUID.NewGuid: TGUID;
begin
  // 16 bytes of the isolate's source of random numbers, read in written order, with the version
  // 4 and the variant of RFC 9562 set
  Result := TGUID.Create(System.Native.GuidRandomBytes, True);
  Result.D3 := (Result.D3 and $0FFF) or $4000;
  Result.D4[0] := (Result.D4[0] and $3F) or $80;
end;

class function TGUID.Empty: TGUID;
begin
  Result := Default(TGUID);
end;

function TGUID.ToByteArray: TArray<Byte>;
begin
  SetLength(Result, 16);
  GuidPutBytes(Result, 0, 4, D1, False);
  GuidPutBytes(Result, 4, 2, D2, False);
  GuidPutBytes(Result, 6, 2, D3, False);
  for var I := 0 to 7 do
    Result[8 + I] := D4[I];
end;

function TGUID.ToString: string;
begin
  Result := '{' + IntToHex(D1, 8) + '-' + IntToHex(D2, 4) + '-' + IntToHex(D3, 4) + '-' +
      IntToHex(D4[0], 2) + IntToHex(D4[1], 2) + '-';
  for var I := 2 to 7 do
    Result := Result + IntToHex(D4[I], 2);
  Result := Result + '}';
end;

function TGUID.GetHashCode: Int64;
begin
  var Low: UInt64 := 0;
  for var I := 0 to 7 do
    Low := Low shl 8 or D4[I];
  var High: UInt64 := UInt64(D1) shl 32 or UInt64(D2) shl 16 or D3;
  Result := HashCombine(KeyHash(High), KeyHash(Low));
end;

class operator TGUID.Equal(const Left, Right: TGUID): Boolean;
begin
  if (Left.D1 <> Right.D1) or (Left.D2 <> Right.D2) or (Left.D3 <> Right.D3) then
    Exit(False);
  for var I := 0 to 7 do
    if Left.D4[I] <> Right.D4[I] then
      Exit(False);
  Result := True;
end;

class operator TGUID.NotEqual(const Left, Right: TGUID): Boolean;
begin
  Result := not (Left = Right);
end;
