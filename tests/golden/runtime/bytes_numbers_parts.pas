program BytesNumbersPartsCase;

// Numbers converted into a part of an existing array (docs/spec/stdlib/Puy.Bytes/README.md 6):
// longer than the pieces the conversion works in, the elements around the part kept, and seen by
// every variable that holds the array.
uses
  Puy.Bytes, System.SysUtils;

const
  Count = 10000;

begin
  var Data: TBytes;
  SetLength(Data, Count * 8 + 3);
  for var I := 0 to High(Data) do
    Data[I] := I * 31 mod 251;

  var Values: TArray<Cardinal>;
  SetLength(Values, Count + 5);
  var Same := Values;
  Values[1] := 11;
  Values[Count + 2] := 22;
  BytesToArray(Data, 3, Values, 2, Count);
  var Wrong := 0;
  for var I := 0 to Count - 1 do
    if Same[I + 2] <> ReadCardinal(Data, I * 4 + 3) then
      Inc(Wrong);
  WriteLn(Wrong, ' ', Same[1], ' ', Same[Count + 2]);

  var Back: TBytes;
  SetLength(Back, Count * 4 + 6);
  var SameBack := Back;
  Back[4] := 33;
  Back[Count * 4 + 5] := 44;
  ArrayToBytes(Values, 2, Count, Back, 5);
  WriteLn(
    BytesEqual(SameBack, 5, Data, 3, Count * 4), ' ', SameBack[4], ' ', SameBack[Count * 4 + 5]
  );
  WriteLn(BytesEqual(ArrayToBytes(Values, 2, Count), 0, Data, 3, Count * 4));

  var Doubles: TArray<Double>;
  SetLength(Doubles, Count);
  BytesToArray(Data, 0, Doubles, 0, Count, TByteOrder.BigEndian);
  SetLength(Back, Count * 8);
  ArrayToBytes(Doubles, 0, Count, Back, 0, TByteOrder.BigEndian);
  WriteLn(BytesEqual(Back, 0, Data, 0, Count * 8));
end.
