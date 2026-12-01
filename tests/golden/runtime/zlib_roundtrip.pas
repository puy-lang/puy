program ZLibRoundTrip;

// Round-trip each format and level across block boundaries, and check stored block overhead.
uses
  Puy.Random, System.Classes, System.SysUtils, System.ZLib;

function EqualBytes(const A, B: TBytes): Boolean;
begin
  if Length(A) <> Length(B) then
    Exit(False);
  for var I := 0 to High(A) do
    if A[I] <> B[I] then
      Exit(False);
  Result := True;
end;

procedure CheckRoundTrip(const Data: TBytes; Bits: Integer; Level: TZCompressionLevel);
begin
  var Encoded := TMemoryStream.Create;
  var Encoder: TZCompressionStream;
  // Round-trip the output of both destination-first constructors as well.
  if (Bits = 15) and (Level = TZCompressionLevel.zcDefault) then
    Encoder := TZCompressionStream.Create(Encoded)
  else if Bits = -15 then
    Encoder := TZCompressionStream.Create(Encoded, Level, Bits)
  else
    Encoder := TZCompressionStream.Create(Level, Encoded, Bits);
  var Offset := 0;
  while Offset < Length(Data) do
  begin
    var N := Length(Data) - Offset;
    if N > 997 then
      N := 997;
    Encoder.WriteBuffer(Data, Offset, N);
    Inc(Offset, N);
  end;
  // Dropping the last reference writes the trailer and keeps Encoded usable.
  Encoder := nil;
  if Level = TZCompressionLevel.zcNone then
  begin
    var Blocks := (Length(Data) + 32767) div 32768;
    if Blocks = 0 then
      Blocks := 1;
    var Wrapper := 0;
    case Bits of
      8, 15: Wrapper := 6;
      24, 31: Wrapper := 18;
    end;
    Assert(Encoded.Size = Length(Data) + Blocks * 5 + Wrapper, 'stored block size');
  end
  else if (Length(Data) = 100000) then
    Assert(Encoded.Size < 2000, 'LZ77 compresses repeated data');

  Encoded.Position := 0;
  var Decoder := TZDecompressionStream.Create(Encoded, Bits);
  var Restored: TBytes;
  SetLength(Restored, Length(Data));
  Offset := 0;
  while Offset < Length(Restored) do
  begin
    var N := Length(Restored) - Offset;
    if N > 4093 then
      N := 4093;
    Decoder.ReadBuffer(Restored, Offset, N);
    Inc(Offset, N);
  end;
  var Tail: TBytes := [0];
  Assert(Decoder.Read(Tail, 1) = 0, 'end of stream');
  Assert(Decoder.Position = Length(Data), 'decompressed position');
  Assert(EqualBytes(Data, Restored), 'round-trip bytes');
end;

begin
  var Pattern: TBytes;
  SetLength(Pattern, 100000);
  for var I := 0 to High(Pattern) do
    Pattern[I] := I mod 19;
  var Random := TRandom.Create(42);
  var Noise := Random.NextBytes(65536);
  var Empty: TBytes := nil;
  var SingleByte: TBytes := [255];
  var Windows: TArray<Integer> := [8, 15, -8, -15, 24, 31];
  for var Bits in Windows do
  begin
    for var Level := TZCompressionLevel.zcNone to TZCompressionLevel.zcMax do
    begin
      CheckRoundTrip(Empty, Bits, Level);
      CheckRoundTrip(SingleByte, Bits, Level);
      CheckRoundTrip(Pattern, Bits, Level);
      CheckRoundTrip(Noise, Bits, Level);
    end;
    WriteLn(Bits, ' ok');
  end;
end.
