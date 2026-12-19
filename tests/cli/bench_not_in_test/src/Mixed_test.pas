// `puy test` does not run the benchmarks, nor count them (test.md 1); `TBenchmark` is made only by
// `puy bench` (Puy.Testing/README.md 9): ENotSupportedException elsewhere.
unit Mixed_test;

interface

uses
  Puy.Testing, System.SysUtils;

[Test]
procedure MakesOne;

[Benchmark]
procedure Measured(const B: TBenchmark);

implementation

procedure MakesOne;
begin
  TBenchmark.Create;
end;

procedure Measured(const B: TBenchmark);
begin
  raise Exception.Create('not run');
end;

end.
