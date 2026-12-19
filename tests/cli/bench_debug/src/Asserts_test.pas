// `puy bench --debug` measures a debug build: `Assert` is compiled, and a failed one is a FAIL
// (test.md 15.1, 15.2); the line of the run names the build.
unit Asserts_test;

interface

uses
  Puy.Testing;

[Benchmark]
procedure BenchAsserts(const B: TBenchmark);

implementation

procedure BenchAsserts(const B: TBenchmark);
begin
  for var I := 1 to B.N do
    Assert(I < 0);
end;

end.
