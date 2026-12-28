program BytesNumbersErrorsCase;

// The conversions of numbers in bytes with a range out of an array, and with bytes that are not a
// whole number of values (docs/spec/stdlib/Puy.Bytes/README.md 1 and 6): nothing is written then,
// and MaxInt does not overflow.
uses
  Puy.Bytes, System.SysUtils;

type
  TCheck = reference to procedure;

procedure Check(const Name: string; const Run: TCheck);
begin
  try
    Run();
    WriteLn(Name, ': no error');
  except
    on E: Exception do
      WriteLn(Name, ': ', E.ClassName, ': ', E.Message);
  end;
end;

begin
  var D: TBytes := [1, 2, 3, 4, 5, 6, 7];
  var V: TArray<Integer> := [10, 20, 30];
  var L: TArray<Int64> := [1, 2, 3];
  var Empty: TBytes := [];

  Check('whole Word', procedure begin BytesToWords(D) end);
  Check('whole Cardinal', procedure begin BytesToCardinals(D) end);
  Check('whole Double', procedure begin BytesToDoubles(D) end);
  Check('range', procedure begin BytesToIntegers(D, 0, 2) end);
  Check('range offset', procedure begin BytesToIntegers(D, 4, 1) end);
  Check('range negative offset', procedure begin BytesToIntegers(D, -1, 1) end);
  Check('range negative count', procedure begin BytesToInt64s(D, 0, -1) end);
  Check('range large', procedure begin BytesToInt64s(D, MaxInt, MaxInt) end);
  Check('range past the end', procedure begin BytesToWords(D, 8, 0) end);
  Check('range empty', procedure begin WriteLn(Length(BytesToWords(D, 7, 0))) end);
  Check('into bytes', procedure begin BytesToArray(D, 0, V, 0, 2) end);
  Check('into values', procedure begin BytesToArray(D, 0, V, 3, 1) end);
  Check('into large', procedure begin BytesToArray(Empty, 0, V, MaxInt, 0) end);
  Check('from values', procedure begin ArrayToBytes(V, 2, 2) end);
  Check('from negative', procedure begin ArrayToBytes(V, -1, 1) end);
  Check('from large', procedure begin ArrayToBytes(L, 1, MaxInt) end);
  Check('from into bytes', procedure begin ArrayToBytes(V, 0, 2, D, 0) end);
  Check('from into values', procedure begin ArrayToBytes(V, 0, 4, D, 0) end);
  Check('read', procedure begin ReadCardinal(D, 4) end);
  Check('read half', procedure begin ReadUInt64(D, 0) end);
  Check('read negative', procedure begin ReadWord(D, -1) end);
  Check('write', procedure begin WriteInteger(D, 4, 0) end);
  Check('write half', procedure begin WriteDouble(D, 0, 0) end);
  WriteLn(Length(BytesToSingles(nil)), ' ', Length(BytesToSingles(Empty)), ' ',
    Length(ArrayToBytes(BytesToUInt64s(nil))));
  for var B in D do
    Write(B, ' ');
  for var I in V do
    Write(I, ' ');
  WriteLn;
end.
