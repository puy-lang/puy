// Reads a dotted quad extending to the end of S, either alone or at the end of IPv6.
function ReadIPv4(const S: string; Start, Offset: Integer; var Address: TIPAddress): Boolean;
begin
  var P := Start;
  for var I := 0 to 3 do
  begin
    if (P > Length(S)) or (S[P] < '0') or (S[P] > '9') then
      Exit(False);
    var First := P;
    var Value := 0;
    while (P <= Length(S)) and (S[P] >= '0') and (S[P] <= '9') do
    begin
      Value := Value * 10 + Ord(S[P]) - Ord('0');
      if (Value > 255) or ((P > First) and (S[First] = '0')) then
        Exit(False);
      Inc(P);
    end;
    Address.FBytes[Offset + I] := Byte(Value);
    if I < 3 then
    begin
      if (P > Length(S)) or (S[P] <> '.') then
        Exit(False);
      Inc(P);
    end;
  end;
  Result := P > Length(S);
end;

function HexDigit(C: Char): Integer;
begin
  case C of
    '0'..'9': Result := Ord(C) - Ord('0');
    'a'..'f': Result := Ord(C) - Ord('a') + 10;
    'A'..'F': Result := Ord(C) - Ord('A') + 10;
  else
    Result := -1;
  end;
end;

// Collects the explicit bytes first, then opens up the gap represented by "::".
function ReadIPv6(const S: string; var Address: TIPAddress): Boolean;
begin
  var Last := Length(S);
  var P := 1;
  var Count := 0;
  var Gap := -1;
  if S[1] = ':' then
  begin
    if (Last < 2) or (S[2] <> ':') then
      Exit(False);
    Gap := 0;
    P := 3;
  end;
  while P <= Last do
  begin
    if Count = 16 then
      Exit(False);
    var Start := P;
    var Value := 0;
    while P <= Last do
    begin
      var Digit := HexDigit(S[P]);
      if Digit < 0 then
        Break;
      if P - Start = 4 then
        Exit(False);
      Value := Value * 16 + Digit;
      Inc(P);
    end;
    if P = Start then
      Exit(False);
    if (P <= Last) and (S[P] = '.') then
    begin
      if (Count > 12) or not ReadIPv4(S, Start, Count, Address) then
        Exit(False);
      Count := Count + 4;
      Break;
    end;
    Address.FBytes[Count] := Byte(Value shr 8);
    Address.FBytes[Count + 1] := Byte(Value and $FF);
    Count := Count + 2;
    if P > Last then
      Break;
    if S[P] <> ':' then
      Exit(False);
    Inc(P);
    if (P <= Last) and (S[P] = ':') then
    begin
      if Gap >= 0 then
        Exit(False);
      Gap := Count;
      Inc(P);
    end
    else if P > Last then
      Exit(False);
  end;
  if Gap < 0 then
    Exit(Count = 16);
  if Count = 16 then
    Exit(False);
  var Missing := 16 - Count;
  for var I := Count - 1 downto Gap do
    Address.FBytes[I + Missing] := Address.FBytes[I];
  for var I := Gap to Gap + Missing - 1 do
    Address.FBytes[I] := 0;
  Result := True;
end;

class function TIPAddress.Parse(const S: string): TIPAddress;
begin
  if not TryParse(S, Result) then
    raise EConvertError.Create('''' + S + ''' is not a valid IP address');
end;

class function TIPAddress.TryParse(const S: string; out Address: TIPAddress): Boolean;
begin
  var Parsed := Default(TIPAddress);
  Address := Parsed;
  if S = '' then
    Exit(False);
  if Pos(':', S) > 0 then
  begin
    Parsed.FFamily := TAddressFamily.IPv6;
    Result := ReadIPv6(S, Parsed);
  end
  else
    Result := ReadIPv4(S, 1, 0, Parsed);
  if Result then
    Address := Parsed;
end;

class function TIPAddress.FromBytes(const Bytes: TBytes): TIPAddress;
begin
  Result := Default(TIPAddress);
  case Length(Bytes) of
    4: Result.FFamily := TAddressFamily.IPv4;
    16: Result.FFamily := TAddressFamily.IPv6;
  else
    raise EArgumentException.Create(
      'TIPAddress.FromBytes: the length must be 4 or 16, not ' +
          IntToStr(Length(Bytes))
    );
  end;
  for var I := 0 to High(Bytes) do
    Result.FBytes[I] := Bytes[I];
end;

class function TIPAddress.Any: TIPAddress;
begin
  Result := Default(TIPAddress);
end;

class function TIPAddress.IPv6Any: TIPAddress;
begin
  Result := Default(TIPAddress);
  Result.FFamily := TAddressFamily.IPv6;
end;

class function TIPAddress.Loopback: TIPAddress;
begin
  Result := Any;
  Result.FBytes[0] := 127;
  Result.FBytes[3] := 1;
end;

class function TIPAddress.IPv6Loopback: TIPAddress;
begin
  Result := IPv6Any;
  Result.FBytes[15] := 1;
end;

function TIPAddress.ByteCount: Integer;
begin
  if FFamily = TAddressFamily.IPv4 then
    Exit(4);
  Result := 16;
end;

function TIPAddress.GetBytes: TBytes;
begin
  SetLength(Result, ByteCount);
  for var I := 0 to High(Result) do
    Result[I] := FBytes[I];
end;

function TIPAddress.Group(Index: Integer): Integer;
begin
  Result := (Integer(FBytes[Index * 2]) shl 8) or FBytes[Index * 2 + 1];
end;

function TIPAddress.IPv4String(Offset: Integer): string;
begin
  Result := IntToStr(FBytes[Offset]) + '.' + IntToStr(FBytes[Offset + 1]) + '.' +
      IntToStr(FBytes[Offset + 2]) + '.' + IntToStr(FBytes[Offset + 3]);
end;

function TIPAddress.ToString: string;
begin
  if FFamily = TAddressFamily.IPv4 then
    Exit(IPv4String(0));

  var BestStart := -1;
  var BestLength := 0;
  var RunLength := 0;
  for var I := 0 to 7 do
  begin
    if Group(I) = 0 then
    begin
      Inc(RunLength);
      if (RunLength >= 2) and (RunLength > BestLength) then
      begin
        BestStart := I + 1 - RunLength;
        BestLength := RunLength;
      end;
    end
    else
      RunLength := 0;
  end;
  if (BestStart = 0) and (BestLength = 5) and (Group(5) = $FFFF) then
    Exit('::ffff:' + IPv4String(12));

  Result := '';
  var I := 0;
  while I < 8 do
  begin
    if I = BestStart then
    begin
      Result := Result + '::';
      I := I + BestLength;
    end
    else
    begin
      if (I > 0) and (I <> BestStart + BestLength) then
        Result := Result + ':';
      Result := Result + LowerCase(IntToHex(Group(I), 1));
      Inc(I);
    end;
  end;
end;

function TIPAddress.IsLoopback: Boolean;
begin
  if FFamily = TAddressFamily.IPv4 then
    Exit(FBytes[0] = 127);
  Result := Self = IPv6Loopback;
end;

function TIPAddress.IsUnspecified: Boolean;
begin
  for var I := 0 to ByteCount - 1 do
    if FBytes[I] <> 0 then
      Exit(False);
  Result := True;
end;

class operator TIPAddress.Equal(const A, B: TIPAddress): Boolean;
begin
  // The unused bytes of an IPv4 address are always zero.
  Result := (A.FFamily = B.FFamily) and KeyEquals(A.FBytes, B.FBytes);
end;

function TIPAddress.GetHashCode: Int64;
begin
  Result := HashCombine(KeyHash(FFamily), KeyHash(FBytes));
end;

class operator TIPAddress.NotEqual(const A, B: TIPAddress): Boolean;
begin
  Result := not (A = B);
end;
