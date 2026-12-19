program MathRandomFromMixed;

// RandomFrom of System.Math with constants of different types: the Integer version cannot take
// them and the type argument of the generic one is not inferred (generics.md 5.2), so E0735 names
// the conflicting types. RandomFrom<Double>([1, 2.5]) is the way to write it (runtime/math_random_sequence).

uses
  System.Math;

begin
  WriteLn(RandomFrom([1, 2.5]));
  WriteLn(RandomFrom([3, 10000000000]));
end.
