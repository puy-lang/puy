program SystemRandomErrors;

// Random takes no argument or one of an integer type (docs/spec/stdlib/System/Random.md 1),
// Randomize none; RandSeed reads and assigns like a variable but is not one, so it cannot be
// passed to a var parameter or be the variable of a for loop.

procedure Bump(var X: Int64);
begin
  X := X + 1;
end;

begin
  WriteLn(Random(1.5));
  WriteLn(Random(1, 2));
  Randomize(1);
  Bump(RandSeed);
  for RandSeed := 1 to 2 do
    WriteLn;
  RandSeed := 'a';
end.
