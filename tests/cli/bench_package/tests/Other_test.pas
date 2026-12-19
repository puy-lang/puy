// A benchmark of `tests/`, measured after those of `src/` (by the names of the units).
unit Other_test;

interface

uses
  Puy.Testing;

[Benchmark]
procedure Empty(const B: TBenchmark);

implementation

procedure Empty(const B: TBenchmark);
begin
  for var I := 1 to B.N do
  begin
  end;
end;

end.
