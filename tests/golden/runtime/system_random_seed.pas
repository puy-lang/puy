// puy-test: random-seed=42
program SystemRandomSeed;

// The first seed of Random is the isolate's random seed (docs/spec/isolates.md 15.3), which
// PUY_RANDOM_SEED fixes: RandSeed reads it, and RandSeed := 42 gives the same sequence. A
// child isolate starts from its own seed, made from its parent's and its order, not from the
// parent's sequence: assigning RandSeed in the parent does not change it.

uses
  System.SysUtils, Puy.Tasks, Puy.Isolates;

var
  First: Integer;
begin
  WriteLn(RandSeed);
  First := Random(1000000);
  WriteLn(First);
  RandSeed := 42;
  WriteLn('as RandSeed := 42: ', Random(1000000) = First);
  RandSeed := 3;
  WriteLn('first child: ', TIsolate.Run<Int64>(function: Int64 begin Result := RandSeed end).Value);
  WriteLn('second child: ', TIsolate.Run<Int64>(function: Int64 begin Result := RandSeed end).Value);
end.
