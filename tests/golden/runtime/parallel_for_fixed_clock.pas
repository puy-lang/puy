// puy-test: clock=0
program ParallelForFixedClock;

// On the stopped clock of the test runner (docs/design/testing.md 3.2), a program that ends
// right after TParallel.For ends with exit code 0: while the isolates of the pool still run to
// their end, the clock does not jump to the end of the grace period (docs/spec/isolates.md
// 13.6).

uses
  System.SysUtils, Puy.Tasks, Puy.Isolates;

// Locals, so that the anonymous procedure captures the channel (globals are each isolate's own)
procedure Main;
var
  Options: TParallelOptions;
  Results: TChannel<Integer>;
  Sum: Integer;
begin
  // Two isolates, so that the pool is used on every target (isolates.md 17.4)
  Options := Default(TParallelOptions);
  Options.MaxIsolates := 2;
  Results := TChannel<Integer>.Create(10);
  TParallel.&For(1, 4,
    procedure(const N: Integer)
    begin
      Results.Send(N * N);
    end, Options);
  Results.Close;
  Sum := 0;
  for var V in Results do
    Sum := Sum + V;
  WriteLn(Sum);
end;

begin
  Main;
end.
