program BytesNumbersCase;

// Numbers in bytes (docs/spec/stdlib/Puy.Bytes/README.md 6): whole arrays and ranges of each
// type in both orders and back, and one value at an offset.
uses
  Puy.Bytes, System.SysUtils;

procedure Show(const Name: string; const Data: TBytes);
begin
  Write(Name, ':');
  for var B in Data do
    Write(' ', IntToHex(B, 2));
  WriteLn;
end;

const
  Big = TByteOrder.BigEndian;

begin
  var D: TBytes := [
    $01, $02, $03, $84, $FF, $FE, $FD, $FC, $00, $00, $80, $3F, $00, $00, $C0, $7F
  ];

  Write('Word:');
  for var V in BytesToWords(D) do
    Write(' ', V);
  WriteLn;
  Write('Word big:');
  for var V in BytesToWords(D, Big) do
    Write(' ', V);
  WriteLn;
  Write('Integer:');
  for var V in BytesToIntegers(D) do
    Write(' ', V);
  WriteLn;
  Write('Integer big:');
  for var V in BytesToIntegers(D, 1, 3, Big) do
    Write(' ', V);
  WriteLn;
  Write('Cardinal:');
  for var V in BytesToCardinals(D) do
    Write(' ', V);
  WriteLn;
  Write('Cardinal range:');
  for var V in BytesToCardinals(D, 3, 2) do
    Write(' ', V);
  WriteLn;
  Write('Int64:');
  for var V in BytesToInt64s(D) do
    Write(' ', V);
  WriteLn;
  Write('Int64 big:');
  for var V in BytesToInt64s(D, 4, 1, Big) do
    Write(' ', V);
  WriteLn;
  Write('UInt64:');
  for var V in BytesToUInt64s(D) do
    Write(' ', V);
  WriteLn;
  Write('UInt64 big:');
  for var V in BytesToUInt64s(D, 4, 1, Big) do
    Write(' ', V);
  WriteLn;
  WriteLn('Single: ', BytesToSingles(D, 8, 1)[0]:0:2);
  WriteLn('Double big: ', BytesToDoubles([$C0, $09, 0, 0, 0, 0, 0, 0], Big)[0]:0:3);

  // Back to the same bytes, and the other order
  Show('Word', ArrayToBytes(BytesToWords(D)));
  Show('Word big', ArrayToBytes(BytesToWords(D, Big), Big));
  Show('Integer', ArrayToBytes(BytesToIntegers(D)));
  Show('Cardinal', ArrayToBytes(BytesToCardinals(D), Big));
  Show('Int64', ArrayToBytes(BytesToInt64s(D)));
  Show('UInt64', ArrayToBytes(BytesToUInt64s(D), Big));
  // The bits of a NaN stay as they are
  Show('Single', ArrayToBytes(BytesToSingles(D)));
  Show('Double', ArrayToBytes(BytesToDoubles(D)));
  Show('range', ArrayToBytes(BytesToCardinals(D), 1, 2));

  // One value
  WriteLn(ReadWord(D, 3), ' ', ReadWord(D, 3, Big));
  WriteLn(ReadInteger(D, 1), ' ', ReadInteger(D, 1, Big));
  WriteLn(ReadCardinal(D, 1), ' ', ReadCardinal(D, 1, Big));
  WriteLn(ReadInt64(D, 0), ' ', ReadInt64(D, 4, Big));
  WriteLn(ReadUInt64(D, 0), ' ', ReadUInt64(D, 4, Big));
  WriteLn(ReadSingle(D, 8):0:2, ' ', ReadDouble([$C0, $09, 0, 0, 0, 0, 0, 0], 0, Big):0:3);

  var W: TBytes;
  SetLength(W, 10);
  WriteWord(W, 1, $A1B2);
  WriteWord(W, 3, $A1B2, Big);
  Show('WriteWord', W);
  WriteInteger(W, 1, -2);
  WriteInteger(W, 5, -2, Big);
  Show('WriteInteger', W);
  WriteCardinal(W, 1, $F1020304);
  WriteCardinal(W, 5, $F1020304, Big);
  Show('WriteCardinal', W);
  WriteInt64(W, 1, -2);
  Show('WriteInt64', W);
  WriteInt64(W, 1, -2, Big);
  Show('WriteInt64 big', W);
  WriteUInt64(W, 1, $F102030405060708);
  Show('WriteUInt64', W);
  WriteUInt64(W, 1, $F102030405060708, Big);
  Show('WriteUInt64 big', W);
  WriteSingle(W, 1, 1.5);
  WriteSingle(W, 5, 1.5, Big);
  Show('WriteSingle', W);
  WriteDouble(W, 1, -3.125);
  Show('WriteDouble', W);
  WriteDouble(W, 1, -3.125, Big);
  Show('WriteDouble big', W);
end.
