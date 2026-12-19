program MathRandomSequence;

// RandomRange, RandG and RandomFrom of System.Math (docs/spec/stdlib/System.Math/README.md 7) are
// made from the sequence of Random, so after RandSeed := S they give what TRandom.Create(S) gives
// by the same steps. An empty range or array raises EInvalidArgument and leaves the sequence where
// it was. RandomFrom takes its Integer version for [3, 5, 7] and its generic one for other types.

uses
  System.SysUtils, System.Math, Puy.Random;

type
  TColor = (Red, Green, Blue);

var
  R: TRandom;
  I, First: Integer;
  Same: Boolean;
  Ints: TArray<Integer>;
  Bigs: TArray<Int64>;
  Reals: TArray<Double>;
  Words: TArray<string>;
  Empty: TArray<Integer>;
  NoReals: TArray<Double>;
begin
  // Fixed values of seed 0
  RandSeed := 0;
  for I := 1 to 5 do
    Write(RandomRange(1, 101), ' ');
  WriteLn;
  WriteLn(RandG(0, 1):0:15);
  WriteLn(RandomFrom([10, 20, 30, 40]), ' ', RandomFrom(['a', 'b', 'c']));

  // RandomRange(A, B) is A + Next(B - A); a reversed range counts from the smaller end
  RandSeed := 3;
  R := TRandom.Create(3);
  Same := True;
  for I := 1 to 50 do
    if RandomRange(5, 12) <> 5 + R.Next(7) then
      Same := False;
  for I := 1 to 50 do
    if RandomRange(12, 5) <> 5 + R.Next(7) then
      Same := False;
  for I := 1 to 50 do
    if RandomRange(-2147483647 - 1, 2147483647) <> Low(Integer) + R.NextInt64(4294967295) then
      Same := False;
  WriteLn('RandomRange as Next: ', Same);

  // RandG is NextGaussian(Mean, StdDev), to the bit
  RandSeed := 4;
  R := TRandom.Create(4);
  Same := True;
  for I := 1 to 50 do
    if RandG(10, 2.5) <> R.NextGaussian(10, 2.5) then
      Same := False;
  for I := 1 to 50 do
    if RandG(-1, -3) <> R.NextGaussian(-1, -3) then
      Same := False;
  WriteLn('RandG as NextGaussian: ', Same);
  WriteLn('RandG(7, 0): ', RandG(7, 0):0:1);

  // RandomFrom is the element at Next(Length), for any element type
  SetLength(Ints, 5);
  for I := 0 to 4 do
    Ints[I] := I * I;
  Bigs := [Int64(10000000000), Int64(20000000000), Int64(30000000000)];
  Reals := [0.25, 0.5];
  Words := ['zero', 'one', 'two'];
  RandSeed := 6;
  R := TRandom.Create(6);
  Same := True;
  for I := 1 to 20 do
  begin
    if RandomFrom(Ints) <> Ints[R.Next(5)] then
      Same := False;
    if RandomFrom(Bigs) <> Bigs[R.Next(3)] then
      Same := False;
    if RandomFrom(Reals) <> Reals[R.Next(2)] then
      Same := False;
    if RandomFrom(Words) <> Words[R.Next(3)] then
      Same := False;
    if RandomFrom([TColor.Red, TColor.Green, TColor.Blue]) <> TColor(R.Next(3)) then
      Same := False;
    if RandomFrom<Double>([1, 2.5]) <> 1 + 1.5 * R.Next(2) then
      Same := False;
  end;
  WriteLn('RandomFrom as Next: ', Same);
  WriteLn(RandomFrom([42]), ' ', RandomFrom([1.5]):0:1, ' ', RandomFrom(['only']));

  // An empty range or array raises and draws nothing
  RandSeed := 9;
  First := Random(1000);
  RandSeed := 9;
  try
    WriteLn(RandomRange(5, 5));
  except
    on E: EInvalidArgument do
      WriteLn(E.ClassName, ': ', E.Message);
  end;
  try
    WriteLn(RandomRange(-1, -1));
  except
    on E: EMathError do
      WriteLn(E.ClassName, ': ', E.Message);
  end;
  try
    WriteLn(RandomFrom(Empty));
  except
    on E: EInvalidArgument do
      WriteLn(E.ClassName, ': ', E.Message);
  end;
  try
    WriteLn(RandomFrom(NoReals):0:1);
  except
    on E: EInvalidArgument do
      WriteLn(E.ClassName, ': ', E.Message);
  end;
  WriteLn('not moved: ', Random(1000) = First);
end.
