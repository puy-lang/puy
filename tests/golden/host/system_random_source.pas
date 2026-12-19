// puy-test: random=7, random-seed=none
program SystemRandomSource;

// Without a fixed seed, the first seed of Random is 8 bytes of the host's source of random
// numbers, little-endian (the runner's source repeats the bytes of the value given), and so is
// the seed Randomize takes. Randomize makes the sequence again from that seed.

var
  First: Integer;
begin
  WriteLn(RandSeed);
  RandSeed := 0;
  Randomize;
  WriteLn(RandSeed);
  First := Random(1000000);
  RandSeed := 7;
  WriteLn('as RandSeed := 7: ', Random(1000000) = First);
end.
