program CaseManyLabels64;

// The binary search of a `case` with many labels (semantics.md 4.10) at the ends of `Int64` and
// `UInt64`: labels at both ends, ranges that reach them, `UInt64` values past the greatest `Int64`
// (compared without a sign), and labels that cover every value. Not a diff case: not every
// compiler takes a 64-bit selector.

function Signed(N: Int64): Integer;
begin
  Result := 0;
  case N of
    High(Int64): Result := 1;
    Low(Int64): Result := 2;
    Low(Int64) + 1 .. Low(Int64) + 3: Result := 3;
    High(Int64) - 3 .. High(Int64) - 1: Result := 4;
    -1: Result := 5;
    0: Result := 6;
    1: Result := 7;
    4294967296: Result := 8;
    -4294967296: Result := 9;
    100: Result := 10;
    102: Result := 11;
    104: Result := 12;
    106: Result := 13;
    108: Result := 14;
    110: Result := 15;
    112: Result := 16;
    114: Result := 17;
    116: Result := 18;
    118: Result := 19;
    120: Result := 20;
    122: Result := 21;
  else
    Result := -1;
  end;
end;

function Unsigned(N: UInt64): Integer;
begin
  Result := 0;
  case N of
    18446744073709551615: Result := 1;
    0: Result := 2;
    9223372036854775807: Result := 3;
    9223372036854775808: Result := 4;
    9223372036854775809 .. 9223372036854775819: Result := 5;
    18446744073709551600 .. 18446744073709551614: Result := 6;
    1 .. 9: Result := 7;
    100: Result := 10;
    102: Result := 11;
    104: Result := 12;
    106: Result := 13;
    108: Result := 14;
    110: Result := 15;
    112: Result := 16;
    114: Result := 17;
    116: Result := 18;
    118: Result := 19;
    120: Result := 20;
    122: Result := 21;
  end;
end;

// Every value has a label: the ends are not compared
function Covered(N: Int64): Integer;
begin
  Result := 0;
  case N of
    Low(Int64) .. -100: Result := 1;
    -99 .. -10: Result := 2;
    -9 .. -1: Result := 3;
    0: Result := 4;
    1: Result := 5;
    2: Result := 6;
    3: Result := 7;
    4 .. 9: Result := 8;
    10 .. 99: Result := 9;
    100 .. 199: Result := 10;
    200 .. 299: Result := 11;
    300 .. High(Int64): Result := 12;
  else
    Result := -1;
  end;
end;

begin
  for var N in [Low(Int64), Low(Int64) + 1, Low(Int64) + 3, Low(Int64) + 4, -4294967297,
    -4294967296, -4294967295, -2, -1, 0, 1, 2, 99, 100, 101, 102, 121, 122, 123, 4294967295,
    4294967296, 4294967297, High(Int64) - 4, High(Int64) - 3, High(Int64) - 1, High(Int64)] do
    Write(Signed(N), ' ');
  WriteLn;
  var U: TArray<UInt64> := [0, 1, 9, 10, 99, 100, 101, 122, 123, 9223372036854775806,
    9223372036854775807, 9223372036854775808, 9223372036854775809, 9223372036854775819,
    9223372036854775820, 18446744073709551599, 18446744073709551600, 18446744073709551614,
    18446744073709551615];
  for var N in U do
    Write(Unsigned(N), ' ');
  WriteLn;
  for var N in [Low(Int64), -100, -99, -10, -9, -1, 0, 1, 2, 3, 4, 9, 10, 99, 100, 199, 200, 299,
    300, High(Int64)] do
    Write(Covered(N), ' ');
  WriteLn;
end.
