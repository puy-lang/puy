// SIGINT interrupts the second benchmark. The text report includes only completed benchmarks,
// including in the comparison, and the process ends by the signal.
unit Interrupt_test;

interface

implementation

uses
  Puy.Testing, Puy.Process, System.SysUtils;

[Benchmark]
procedure First(const B: TBenchmark);
begin
  B.StopTimer;
  B.ResetTimer;
end;

[Benchmark]
procedure Second(const B: TBenchmark);
begin
  // The shell's parent is the puy process.
  TCommand.Create('/bin/sh').Args(['-c', 'kill -INT $PPID']).Status;
  Sleep(60000);
end;

[Benchmark]
procedure Third(const B: TBenchmark);
begin
  raise EInvalidOp.Create('must not run');
end;

end.
