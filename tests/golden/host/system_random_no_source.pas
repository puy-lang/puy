// puy-test: no-random, random-seed=none
program SystemRandomNoSource;

// Without a source of random numbers granted and without a fixed seed, Random, reading
// RandSeed and Randomize raise ENotSupportedException rather than running from a fixed seed
// (requirements §8.9); once RandSeed is assigned, Random gives that seed's sequence.

uses
  System.SysUtils;

begin
  try
    WriteLn(Random(10));
  except
    on E: ENotSupportedException do
      WriteLn(E.ClassName, ': ', E.Message, ' ', E.ErrorKind);
  end;
  try
    WriteLn(Random);
  except
    on E: ENotSupportedException do
      WriteLn(E.ClassName, ': ', E.Message);
  end;
  try
    WriteLn(RandSeed);
  except
    on E: ENotSupportedException do
      WriteLn(E.ClassName, ': ', E.Message);
  end;
  try
    Randomize;
  except
    on E: ENotSupportedException do
      WriteLn(E.ClassName, ': ', E.Message);
  end;
  RandSeed := 0;
  WriteLn(RandSeed, ' ', Random(1000));
end.
