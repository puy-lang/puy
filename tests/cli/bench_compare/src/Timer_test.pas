// The report of `puy bench --format json` (test.md 15.4), and `N` (15.2): a benchmark whose timer
// is stopped measures (almost) nothing, so `N` grows by 100 times up to its limit of a billion,
// and the code it leaves out (here the whole of it) is not measured, nor what it allocates. The
// times are masked by the test.
unit Timer_test;

interface

uses
  Puy.Testing, System.SysUtils;

[Benchmark]
procedure Stopped(const B: TBenchmark);

[Benchmark]
procedure Reset(const B: TBenchmark);

[Benchmark, Skip]
procedure Skipped(const B: TBenchmark);

[Benchmark]
procedure Fails(const B: TBenchmark);

implementation

procedure Stopped(const B: TBenchmark);
var
  S: string;
begin
  B.StopTimer;
  S := StringOfChar('x', 1000);
  if Length(S) <> 1000 then
    raise Exception.Create('not measured');
  B.StopTimer;
end;

procedure Reset(const B: TBenchmark);
var
  S: string;
begin
  S := StringOfChar('x', 1000);
  if Length(S) <> 1000 then
    raise Exception.Create('not measured');
  B.ResetTimer;
  B.StopTimer;
  B.StartTimer;
  B.StopTimer;
end;

procedure Skipped(const B: TBenchmark);
begin
end;

procedure Fails(const B: TBenchmark);
begin
  WriteLn('measuring');
  raise EInvalidOp.Create('broken');
end;

end.
