// ===== TBenchmark (docs/spec/stdlib/Puy.Testing/README.md chapter 9) =====

type
  // What `puy bench` passes to a benchmark (a routine with [Benchmark]): N is the number of times
  // to run the code to measure, in a loop such as `for var I := 1 to B.N do`. The timer runs
  // while the benchmark runs; StopTimer and StartTimer leave work out of the measurement, and
  // ResetTimer forgets what was measured so far (the preparation before the loop). Only the
  // runner of `puy bench` makes one: elsewhere Create raises ENotSupportedException.
  TBenchmark = class(TRefObject)
  private
    FN: Int64;
  public
    constructor Create;
    procedure StartTimer;
    procedure StopTimer;
    procedure ResetTimer;
    property N: Int64 read FN;
  end;
