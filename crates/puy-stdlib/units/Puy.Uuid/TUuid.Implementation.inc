// ===== TUuid (docs/spec/stdlib/Puy.Uuid/README.md) =====

const
  // rand_b, the low 62 bits of the 74 that follow the time of a version 7 UUID
  UuidRandBLimit: UInt64 = UInt64(1) shl 62;
  // rand_a, the high 12 bits
  UuidRandALimit = 1 shl 12;

var
  // The last version 7 UUID made in this isolate (unit variables belong to one isolate): its
  // time in milliseconds and its 74 bits as rand_a and rand_b. UuidMadeV7 is False before the
  // first.
  UuidMadeV7: Boolean;
  UuidLastMillis: Int64;
  UuidLastRandA: Cardinal;
  UuidLastRandB: UInt64;

// The number written by the Count bytes of B from Index, the first the most significant.
function UuidBytesValue(const B: TBytes; Index, Count: Integer): UInt64;
begin
  Result := 0;
  for var I := 0 to Count - 1 do
    Result := Result shl 8 or B[Index + I];
end;

class function TUuid.NewV4: TGUID;
begin
  Result := TGUID.NewGuid;
end;

class function TUuid.NewV7: TGUID;
begin
  // 16 bytes of the isolate's source: the first 10 make rand_a and rand_b of a new millisecond,
  // the first 4 the step within the same millisecond
  var Random := System.Native.GuidRandomBytes;
  // Before 1970 the time is 0 (the field is unsigned)
  var Millis := TInstant.Now.ToUnixMillis;
  if Millis < 0 then
    Millis := 0;
  var RandA: Cardinal;
  var RandB: UInt64;
  if UuidMadeV7 and (Millis <= UuidLastMillis) then
  begin
    // The same millisecond, or the clock went back: the last time, and the last 74 bits plus 1
    // to 2^32 (RFC 9562 6.2, method 2)
    Millis := UuidLastMillis;
    RandA := UuidLastRandA;
    RandB := UuidLastRandB + UuidBytesValue(Random, 0, 4) + 1;
    if RandB >= UuidRandBLimit then
    begin
      RandB := RandB - UuidRandBLimit;
      Inc(RandA);
    end;
    if RandA >= UuidRandALimit then
    begin
      // The 74 bits overflowed: the next millisecond, with new random bits
      Inc(Millis);
      RandA := UuidBytesValue(Random, 4, 2) and (UuidRandALimit - 1);
      RandB := UuidBytesValue(Random, 6, 8) and (UuidRandBLimit - 1);
    end;
  end
  else
  begin
    RandA := UuidBytesValue(Random, 0, 2) and (UuidRandALimit - 1);
    RandB := UuidBytesValue(Random, 2, 8) and (UuidRandBLimit - 1);
  end;
  UuidMadeV7 := True;
  UuidLastMillis := Millis;
  UuidLastRandA := RandA;
  UuidLastRandB := RandB;
  // unix_ts_ms (48 bits), the version 7 and rand_a, the variant 10 and rand_b
  Result := Default(TGUID);
  Result.D1 := Cardinal(Millis shr 16);
  Result.D2 := Word(Millis and $FFFF);
  Result.D3 := Word($7000 or RandA);
  Result.D4[0] := Byte($80 or (RandB shr 56));
  for var I := 1 to 7 do
    Result.D4[I] := Byte((RandB shr (8 * (7 - I))) and $FF);
end;

class function TUuid.TryParse(const S: string; out Value: TGUID): Boolean;
begin
  // TGUID reads the form in braces; the bare form is the same inside them
  if Length(S) = 36 then
    Result := TGUID.TryParse('{' + S + '}', Value)
  else
    Result := TGUID.TryParse(S, Value);
end;

class function TUuid.Parse(const S: string): TGUID;
begin
  if not TryParse(S, Result) then
    raise EConvertError.Create('''' + S + ''' is not a valid UUID');
end;

class function TUuid.ToString(const Value: TGUID): string;
begin
  Result := Value.ToString;
  // {XXXXXXXX-XXXX-XXXX-XXXX-XXXXXXXXXXXX} without the braces, in lowercase
  Result := LowerCase(Copy(Result, 2, 36));
end;

class function TUuid.ToBytes(const Value: TGUID): TBytes;
begin
  SetLength(Result, 16);
  for var I := 0 to 3 do
    Result[I] := Byte((Value.D1 shr (8 * (3 - I))) and $FF);
  Result[4] := Byte(Value.D2 shr 8);
  Result[5] := Byte(Value.D2 and $FF);
  Result[6] := Byte(Value.D3 shr 8);
  Result[7] := Byte(Value.D3 and $FF);
  for var I := 0 to 7 do
    Result[8 + I] := Value.D4[I];
end;

class function TUuid.FromBytes(const Bytes: TBytes): TGUID;
begin
  if Length(Bytes) <> 16 then
    raise EArgumentException.Create('a UUID takes 16 bytes, found ' + IntToStr(Length(Bytes)));
  Result := TGUID.Create(Bytes, True);
end;

class function TUuid.Version(const Value: TGUID): Integer;
begin
  Result := Value.D3 shr 12;
end;

class function TUuid.Timestamp(const Value: TGUID): TInstant;
begin
  if Version(Value) <> 7 then
    raise EArgumentException.Create(
      'the UUID is of version ' + IntToStr(Version(Value)) +
          ', not 7'
    );
  Result := TInstant.FromUnixMillis(Int64(Value.D1) shl 16 or Value.D2);
end;

class function TUuid.&Nil: TGUID;
begin
  Result := Default(TGUID);
end;

class function TUuid.Max: TGUID;
begin
  Result := Default(TGUID);
  Result.D1 := $FFFFFFFF;
  Result.D2 := $FFFF;
  Result.D3 := $FFFF;
  for var I := 0 to 7 do
    Result.D4[I] := $FF;
end;
