// `puy bench` (test.md 15): the benchmarks of the test units are measured in a release build (the
// `Assert` of `BenchAsserts` is not compiled), in the order of the test table; the tests are not
// run. A benchmark of a class runs between `[Setup]` and `[TearDown]`; a `[Skip]` one is not
// measured; one that raises is an ERROR with what it wrote, and the run fails.
unit Calc_test;

interface

uses
  Calc, Puy.Testing, System.SysUtils;

[Test]
procedure Adds;

[Benchmark]
procedure BenchAdd(const B: TBenchmark);

[Benchmark]
procedure BenchAsserts(const B: TBenchmark);

[Benchmark, Skip('later')]
procedure BenchLater(const B: TBenchmark);

[Benchmark]
procedure BenchFails(const B: TBenchmark);

type
  TSumBench = class
  private
    FData: TArray<Integer>;
  public
    [Setup]
    procedure Prepare;
    [TearDown]
    procedure Done;
    [Benchmark]
    procedure Sum(const B: TBenchmark);
  end;

implementation

procedure Adds;
begin
  raise Exception.Create('the tests are not run');
end;

procedure BenchAdd(const B: TBenchmark);
var
  S: Integer;
begin
  S := 0;
  for var I := 1 to B.N do
    S := Add(S, 1);
end;

procedure BenchAsserts(const B: TBenchmark);
begin
  for var I := 1 to B.N do
    Assert(False);
end;

procedure BenchLater(const B: TBenchmark);
begin
  raise Exception.Create('not measured');
end;

procedure BenchFails(const B: TBenchmark);
begin
  WriteLn('N = ', B.N);
  raise EInvalidOp.Create('broken');
end;

procedure TSumBench.Prepare;
begin
  SetLength(FData, 100);
  for var I := 0 to 99 do
    FData[I] := I;
end;

procedure TSumBench.Done;
begin
  if Length(FData) <> 100 then
    raise Exception.Create('Setup did not run');
end;

procedure TSumBench.Sum(const B: TBenchmark);
var
  T: Int64;
begin
  if Length(FData) <> 100 then
    raise Exception.Create('Setup did not run');
  for var I := 1 to B.N do
  begin
    T := 0;
    for var X in FData do
      Inc(T, X);
  end;
end;

end.
