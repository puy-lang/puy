program BytesSearchCase;

// BytesIndexOf and BytesLastIndexOf of Puy.Bytes (docs/spec/stdlib/Puy.Bytes/README.md 4): a byte
// and several bytes, from both ends, within a range, at its edges, not found, an empty value, and
// all the matches in turn.
uses
  Puy.Bytes, System.SysUtils;

var
  Empty: TBytes;

begin
  var Data := TEncoding.UTF8.GetBytes('abcabcabd');
  var Abc := TEncoding.UTF8.GetBytes('abc');
  var A := Byte(Ord('a'));
  var D := Byte(Ord('d'));

  WriteLn('byte: ', BytesIndexOf(Data, A), ' ', BytesIndexOf(Data, D), ' ', BytesIndexOf(Data, 0));
  WriteLn('byte last: ', BytesLastIndexOf(Data, A), ' ', BytesLastIndexOf(Data, D), ' ',
    BytesLastIndexOf(Data, 0));
  WriteLn('byte from: ', BytesIndexOf(Data, A, 1), ' ', BytesIndexOf(Data, A, 7), ' ',
    BytesIndexOf(Data, A, 9));
  WriteLn('byte range: ', BytesIndexOf(Data, A, 1, 2), ' ', BytesIndexOf(Data, A, 1, 3), ' ',
    BytesIndexOf(Data, A, 3, 0));
  WriteLn('byte last range: ', BytesLastIndexOf(Data, A, 1, 5), ' ', BytesLastIndexOf(Data, A, 1, 2),
    ' ', BytesLastIndexOf(Data, A, 6, 1));

  WriteLn('bytes: ', BytesIndexOf(Data, Abc), ' ', BytesIndexOf(Data, [A + 1, D]), ' ',
    BytesIndexOf(Data, [D, D]));
  WriteLn('bytes last: ', BytesLastIndexOf(Data, Abc), ' ', BytesLastIndexOf(Data, [D, D]));
  WriteLn('bytes from: ', BytesIndexOf(Data, Abc, 1), ' ', BytesIndexOf(Data, Abc, 4));
  // A match must lie within the range
  WriteLn('bytes range: ', BytesIndexOf(Data, Abc, 1, 4), ' ', BytesIndexOf(Data, Abc, 1, 5));
  WriteLn('bytes last range: ', BytesLastIndexOf(Data, Abc, 0, 5), ' ',
    BytesLastIndexOf(Data, Abc, 0, 6), ' ', BytesLastIndexOf(Data, Abc, 4, 5));
  WriteLn('whole: ', BytesIndexOf(Data, Data), ' ', BytesLastIndexOf(Data, Data));
  WriteLn('longer: ', BytesIndexOf(Abc, Data), ' ', BytesLastIndexOf(Abc, Data));

  // An empty value is not found, as with `string`
  WriteLn('empty value: ', BytesIndexOf(Data, Empty), ' ', BytesLastIndexOf(Data, Empty), ' ',
    BytesIndexOf(Empty, Empty));
  WriteLn('empty data: ', BytesIndexOf(Empty, A), ' ', BytesLastIndexOf(Empty, A), ' ',
    BytesIndexOf(Empty, Abc), ' ', BytesIndexOf(Empty, A, 0));

  // Overlapping matches from each end
  var Same: TBytes := [7, 7, 7, 7];
  WriteLn('overlap: ', BytesIndexOf(Same, [7, 7]), ' ', BytesLastIndexOf(Same, [7, 7]));

  Write('all:');
  var At := BytesIndexOf(Data, Abc);
  while At >= 0 do
  begin
    Write(' ', At);
    At := BytesIndexOf(Data, Abc, At + Length(Abc));
  end;
  WriteLn;

  // Long data that almost matches everywhere
  var Long: TBytes;
  SetLength(Long, 200000);
  var Value: TBytes;
  SetLength(Value, 50000);
  Value[High(Value)] := 1;
  WriteLn('almost: ', BytesIndexOf(Long, Value), ' ', BytesLastIndexOf(Long, Value));
  Long[150000] := 1;
  WriteLn('once: ', BytesIndexOf(Long, Value), ' ', BytesLastIndexOf(Long, Value));

  // The match is at the position after the one whose failed comparison makes the search change
  // its algorithm (after about 1024 bytes compared in vain), from each end
  SetLength(Long, 0);
  SetLength(Long, 1501);
  Long[1500] := 1;
  SetLength(Value, 0);
  SetLength(Value, 1500);
  Value[1499] := 1;
  WriteLn('next: ', BytesIndexOf(Long, Value));
  Long[1500] := 0;
  Long[0] := 1;
  Value[1499] := 0;
  Value[0] := 1;
  WriteLn('next last: ', BytesLastIndexOf(Long, Value));
end.
