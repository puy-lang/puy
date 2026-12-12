{ TCryptoRandom }

class procedure TCryptoRandom.Fill(var Buffer: TBytes);
begin
  var R := RandomBytes(Length(Buffer));
  for var I := 0 to High(Buffer) do
    Buffer[I] := R[I];
end;

class function TCryptoRandom.Bytes(Count: Integer): TBytes;
begin
  if Count < 0 then
    raise EArgumentOutOfRangeException.CreateFmt('Count must not be negative, found %d', [Count]);
  Result := RandomBytes(Count);
end;

class function TCryptoRandom.UInt64: UInt64;
begin
  Result := RandomUInt64;
end;

class function TCryptoRandom.Range(MinValue, MaxValue: Int64): Int64;
begin
  if MinValue >= MaxValue then
    raise EArgumentOutOfRangeException.CreateFmt(
      'MaxValue must be greater than MinValue, found %d and %d',
      [MinValue, MaxValue]
    );
  Result := RandomRange(MinValue, MaxValue);
end;

class function TCryptoRandom.Token(ByteCount: Integer): string;
begin
  if ByteCount <= 0 then
    raise EArgumentOutOfRangeException.CreateFmt(
      'ByteCount must be positive, found %d',
      [ByteCount]
    );
  Result := TNetEncoding.Base64URL.EncodeBytesToString(RandomBytes(ByteCount));
end;
