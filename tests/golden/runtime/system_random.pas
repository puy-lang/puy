program SystemRandom;

// Random, Random(N) and RandSeed of System (docs/spec/stdlib/System/Random.md): assigning
// RandSeed makes the sequence again from the value, even the same one, and the sequence is the
// one TRandom gives for that seed (the steps of Puy.Random 3). Reading RandSeed gives the seed,
// not the state, so assigning it back starts the sequence over. Random(N) of Integer and Int64
// give the same values; N <= 0 raises EArgumentException and leaves the sequence where it was.
// Every case seeds first, so the output does not depend on the seed the program starts with
// (Randomize, which needs a source of random numbers: host/system_random_source).

uses
  System.SysUtils, Puy.Random;

var
  R: TRandom;
  I: Integer;
  Same: Boolean;
  First, Again: Integer;
  Big: Int64;
  D: Double;
  B: Byte;
begin
  // Seed 0: the values of TRandom.Create(0)
  RandSeed := 0;
  WriteLn(RandSeed);
  R := TRandom.Create(0);
  Same := True;
  for I := 1 to 20 do
    if Random(1000) <> R.Next(1000) then
      Same := False;
  WriteLn('Random(N) as TRandom.Next(N): ', Same);
  D := Random;
  WriteLn('Random as NextDouble: ', D = R.NextDouble, ' ', (D >= 0) and (D < 1));
  Big := Random(Int64(10000000000));
  WriteLn('Random(Int64) as NextInt64: ', Big = R.NextInt64(10000000000));
  WriteLn(RandSeed);

  // The types of the results
  B := 200;
  WriteLn(SizeOf(Random(B)), ' ', SizeOf(Random(Int64(5))), ' ', SizeOf(Random(Cardinal(5))),
    ' ', SizeOf(Random));

  // The same seed again, even the same value, starts over
  RandSeed := 42;
  First := Random(1000000);
  RandSeed := 42;
  Again := Random(1000000);
  WriteLn('again: ', First = Again);
  RandSeed := RandSeed;
  WriteLn('read back: ', Random(1000000) = First);
  System.RandSeed := -7;
  WriteLn(System.RandSeed);
  R := TRandom.Create(-7);
  WriteLn('negative seed: ', Random(MaxInt) = R.Next(MaxInt));

  // Integer and Int64 give the same values for the same width
  RandSeed := 5;
  First := Random(77);
  RandSeed := 5;
  WriteLn('Integer and Int64: ', Random(Int64(77)) = First);

  // An error leaves the sequence where it was
  RandSeed := 9;
  First := Random(100);
  RandSeed := 9;
  try
    WriteLn(Random(0));
  except
    on E: EArgumentException do
      WriteLn(E.ClassName, ': ', E.Message);
  end;
  try
    WriteLn(Random(Int64(-3)));
  except
    on E: EArgumentException do
      WriteLn(E.ClassName, ': ', E.Message);
  end;
  WriteLn('not moved: ', Random(100) = First);
end.
