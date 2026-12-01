// puy-test: clock=0
program ParallelMapFixedClock;

// On the stopped clock of the test runner (docs/design/testing.md 3.2), a program that ends
// right after TParallel.Map ends with exit code 0: while the isolates of the pool still run to
// their end, the clock does not jump to the end of the grace period (docs/spec/isolates.md
// 13.6).

uses
  System.SysUtils, Puy.Isolates;

function Len(const S: string): Integer;
begin
  Result := Length(S);
end;

var
  Options: TParallelOptions;
  Lengths: TArray<Integer>;
  I: Integer;
begin
  // Two isolates, so that the pool is used on every target (isolates.md 17.4)
  Options := Default(TParallelOptions);
  Options.MaxIsolates := 2;
  Lengths := TParallel.Map<string, Integer>(['a', 'bb', 'ccc', 'dddd', 'eeeee'], Len, Options);
  for I in Lengths do
    Write(I, ' ');
  WriteLn;
end.
