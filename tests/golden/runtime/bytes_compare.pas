program BytesCompareCase;

// BytesEqual, BytesCompare, BytesStartsWith and BytesEndsWith of Puy.Bytes
// (docs/spec/stdlib/Puy.Bytes/README.md 2, 3, 5): whole arrays, ranges, empty arrays and ranges
// at the end, and the order of the bytes as numbers from 0 to 255.
uses
  Puy.Bytes, System.SysUtils;

var
  Empty: TBytes;

begin
  var A: TBytes := [1, 2, 3, 4, 5];
  var B: TBytes := [9, 2, 3, 4, 8, 7];

  WriteLn('equal: ', BytesEqual(A, [1, 2, 3, 4, 5]), ' ', BytesEqual(A, A));
  WriteLn('last differs: ', BytesEqual(A, [1, 2, 3, 4, 6]));
  WriteLn('lengths: ', BytesEqual(A, [1, 2, 3, 4]), ' ', BytesEqual([1, 2, 3, 4], A));
  WriteLn('empty: ', BytesEqual(Empty, nil), ' ', BytesEqual(Empty, []), ' ', BytesEqual(Empty, A));
  WriteLn('range equal: ', BytesEqual(A, 1, B, 1, 3), ' ', BytesEqual(A, 1, A, 1, 4));
  WriteLn('range differs: ', BytesEqual(A, 0, B, 0, 3), ' ', BytesEqual(A, 1, B, 1, 4));
  WriteLn('empty ranges: ', BytesEqual(A, 5, B, 0, 0), ' ', BytesEqual(Empty, 0, B, 6, 0));

  WriteLn('compare: ', BytesCompare(A, A), ' ', BytesCompare(A, B), ' ', BytesCompare(B, A));
  WriteLn('unsigned: ', BytesCompare([$7F], [$80]), ' ', BytesCompare([$FF], [0]));
  WriteLn('prefix: ', BytesCompare([1, 2], [1, 2, 0]), ' ', BytesCompare([1, 2, 0], [1, 2]));
  WriteLn('byte before length: ', BytesCompare([2], [1, 9, 9]), ' ', BytesCompare([1, 9, 9], [2]));
  WriteLn('empty: ', BytesCompare(Empty, nil), ' ', BytesCompare(Empty, A), ' ', BytesCompare(A, Empty));
  WriteLn('range: ', BytesCompare(A, 1, 3, B, 1, 3), ' ', BytesCompare(A, 1, 2, B, 1, 3), ' ',
    BytesCompare(A, 1, 4, B, 1, 4), ' ', BytesCompare(A, 5, 0, B, 6, 0));

  WriteLn('starts: ', BytesStartsWith(A, [1, 2]), ' ', BytesStartsWith(A, [2]), ' ',
    BytesStartsWith(A, A), ' ', BytesStartsWith([1, 2], A));
  WriteLn('starts empty: ', BytesStartsWith(A, Empty), ' ', BytesStartsWith(Empty, Empty), ' ',
    BytesStartsWith(Empty, A));
  WriteLn('starts range: ', BytesStartsWith(A, [2, 3], 1, 2), ' ', BytesStartsWith(A, [2, 3], 1, 1));
  WriteLn('ends: ', BytesEndsWith(A, [4, 5]), ' ', BytesEndsWith(A, [4]), ' ',
    BytesEndsWith(A, A), ' ', BytesEndsWith([4, 5], A));
  WriteLn('ends empty: ', BytesEndsWith(A, Empty), ' ', BytesEndsWith(Empty, Empty), ' ',
    BytesEndsWith(Empty, A));
  WriteLn('ends range: ', BytesEndsWith(A, [3, 4], 1, 3), ' ', BytesEndsWith(A, [3, 4], 3, 1));
end.
