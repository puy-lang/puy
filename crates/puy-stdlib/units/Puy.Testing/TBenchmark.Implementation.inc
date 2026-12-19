// ===== TBenchmark =====

// The timer and the count are the runner's: BenchIterations and BenchTimer (Puy.Testing.Native)
// hand the calls to it, with the isolate's heap.

constructor TBenchmark.Create;
begin
  inherited Create;
  FN := BenchIterations;
end;

procedure TBenchmark.StartTimer;
begin
  BenchTimer(0);
end;

procedure TBenchmark.StopTimer;
begin
  BenchTimer(1);
end;

procedure TBenchmark.ResetTimer;
begin
  BenchTimer(2);
end;
