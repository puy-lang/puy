program IntegerWrappingChecked;

// Truncate, ShiftRightArithmetic and MultiplyHigh of the integer types
// (spec/stdlib/System/Helpers.md 2.1.1) with the range and overflow checks of the caller on:
// negative values, the ends of the types and shift counts out of the width. The program and its
// output are those of integer_wrapping_unchecked, whose checks are off.

{$R+}
{$Q+}

type
  TSmall = 0..300;
  TCount = type Integer;

const
  UnsignedValues: TArray<UInt64> = [
    $0, $1, $2, $FFFFFFFF, $100000000,
    $123456789ABCDEF0, $8000000000000000, $FFFFFFFFFFFFFFFE, $FFFFFFFFFFFFFFFF
  ];
  SignedValues: TArray<Int64> = [
    0, 1, -1, 2, 4294967296,
    -4294967297, 1311768467463790320, Low(Int64), 9223372036854775807
  ];

var
  B: Byte = 200;
  SI: ShortInt = -2;
  W: Word = $FFFE;
  SM: SmallInt = Low(SmallInt);
  C: Cardinal = $80000001;
  I: Integer = Low(Integer);
  U: UInt64 = High(UInt64);
  L: Int64 = Low(Int64) + $1234567890;
  S: TSmall = 300;
  N: TCount = -300;

begin
  // Truncate to Byte, from every integer type, a subrange and a distinct type
  WriteLn(
    Byte.Truncate(B), ' ', Byte.Truncate(SI), ' ', Byte.Truncate(W), ' ', Byte.Truncate(SM), ' ',
    Byte.Truncate(C), ' ', Byte.Truncate(I), ' ', Byte.Truncate(U), ' ', Byte.Truncate(L), ' ',
    Byte.Truncate(S), ' ', Byte.Truncate(N)
  );
  // Truncate to ShortInt, from every integer type, a subrange and a distinct type
  WriteLn(
    ShortInt.Truncate(B), ' ', ShortInt.Truncate(SI), ' ', ShortInt.Truncate(W), ' ',
    ShortInt.Truncate(SM), ' ', ShortInt.Truncate(C), ' ', ShortInt.Truncate(I), ' ',
    ShortInt.Truncate(U), ' ', ShortInt.Truncate(L), ' ', ShortInt.Truncate(S), ' ',
    ShortInt.Truncate(N)
  );
  // Truncate to Word, from every integer type, a subrange and a distinct type
  WriteLn(
    Word.Truncate(B), ' ', Word.Truncate(SI), ' ', Word.Truncate(W), ' ', Word.Truncate(SM), ' ',
    Word.Truncate(C), ' ', Word.Truncate(I), ' ', Word.Truncate(U), ' ', Word.Truncate(L), ' ',
    Word.Truncate(S), ' ', Word.Truncate(N)
  );
  // Truncate to SmallInt, from every integer type, a subrange and a distinct type
  WriteLn(
    SmallInt.Truncate(B), ' ', SmallInt.Truncate(SI), ' ', SmallInt.Truncate(W), ' ',
    SmallInt.Truncate(SM), ' ', SmallInt.Truncate(C), ' ', SmallInt.Truncate(I), ' ',
    SmallInt.Truncate(U), ' ', SmallInt.Truncate(L), ' ', SmallInt.Truncate(S), ' ',
    SmallInt.Truncate(N)
  );
  // Truncate to Cardinal, from every integer type, a subrange and a distinct type
  WriteLn(
    Cardinal.Truncate(B), ' ', Cardinal.Truncate(SI), ' ', Cardinal.Truncate(W), ' ',
    Cardinal.Truncate(SM), ' ', Cardinal.Truncate(C), ' ', Cardinal.Truncate(I), ' ',
    Cardinal.Truncate(U), ' ', Cardinal.Truncate(L), ' ', Cardinal.Truncate(S), ' ',
    Cardinal.Truncate(N)
  );
  // Truncate to Integer, from every integer type, a subrange and a distinct type
  WriteLn(
    Integer.Truncate(B), ' ', Integer.Truncate(SI), ' ', Integer.Truncate(W), ' ',
    Integer.Truncate(SM), ' ', Integer.Truncate(C), ' ', Integer.Truncate(I), ' ',
    Integer.Truncate(U), ' ', Integer.Truncate(L), ' ', Integer.Truncate(S), ' ',
    Integer.Truncate(N)
  );
  // Truncate to UInt64, from every integer type, a subrange and a distinct type
  WriteLn(
    UInt64.Truncate(B), ' ', UInt64.Truncate(SI), ' ', UInt64.Truncate(W), ' ',
    UInt64.Truncate(SM), ' ', UInt64.Truncate(C), ' ', UInt64.Truncate(I), ' ',
    UInt64.Truncate(U), ' ', UInt64.Truncate(L), ' ', UInt64.Truncate(S), ' ', UInt64.Truncate(N)
  );
  // Truncate to Int64, from every integer type, a subrange and a distinct type
  WriteLn(
    Int64.Truncate(B), ' ', Int64.Truncate(SI), ' ', Int64.Truncate(W), ' ',
    Int64.Truncate(SM), ' ', Int64.Truncate(C), ' ', Int64.Truncate(I), ' ',
    Int64.Truncate(U), ' ', Int64.Truncate(L), ' ', Int64.Truncate(S), ' ', Int64.Truncate(N)
  );
  // Truncate of expressions and constants, and as the receiver
  WriteLn(
    Integer.Truncate(Int64(High(Integer)) + 1), ' ', Byte.Truncate(-1), ' ',
    ShortInt.Truncate($80), ' ', Integer.Truncate(5000000000), ' ',
    Integer.Truncate(C).ShiftRightArithmetic(4)
  );
  // ShiftRightArithmetic: the count is taken modulo 32, and modulo 64 for Int64, as shr takes it
  for var Count in [0, 1, 31, 32, 33, 63, 64, 65, -1] do
    WriteLn(
      Count,
      ': ',
      SI.ShiftRightArithmetic(Count),
      ' ',
      SM.ShiftRightArithmetic(Count),
      ' ',
      I.ShiftRightArithmetic(Count),
      ' ',
      Integer(1000).ShiftRightArithmetic(Count),
      ' ',
      High(Integer).ShiftRightArithmetic(Count),
      ' ',
      L.ShiftRightArithmetic(Count),
      ' ',
      Low(Int64).ShiftRightArithmetic(Count),
      ' ',
      High(Int64).ShiftRightArithmetic(Count),
      ' ',
      Int64(-1).ShiftRightArithmetic(Count)
    );
  // MultiplyHigh: the upper 64 bits of the 128-bit product
  for var X in UnsignedValues do
  begin
    for var Y in UnsignedValues do
      Write(UInt64.MultiplyHigh(X, Y), ' ');
    WriteLn;
  end;
  for var X in SignedValues do
  begin
    for var Y in SignedValues do
      Write(Int64.MultiplyHigh(X, Y), ' ');
    WriteLn;
  end;
end.
