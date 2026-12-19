// The most the heap held while the timer ran (test.md 15.2): what the benchmark allocates and
// frees counts, and a `StartTimer` of the running timer does nothing (it does not start the peak
// again). What is allocated before a `ResetTimer` does not count. `N` is not used, so it grows to
// its limit.
unit Peak_test;

interface

uses
  Puy.Testing, System.SysUtils;

[Benchmark]
procedure StartAgain(const B: TBenchmark);

[Benchmark]
procedure AfterReset(const B: TBenchmark);

implementation

procedure Allocate;
var
  S: string;
begin
  S := StringOfChar('x', 100000);
  if Length(S) <> 100000 then
    raise Exception.Create('not allocated');
end;

procedure StartAgain(const B: TBenchmark);
begin
  Allocate;
  B.StartTimer;
end;

procedure AfterReset(const B: TBenchmark);
begin
  Allocate;
  B.ResetTimer;
end;

end.
