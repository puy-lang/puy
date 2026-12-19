// The checks of `[Benchmark]` (attributes.md 5.3): it goes where `[Test]` goes (E0785 on a
// function, and on a test), takes no arguments (E0705), and its routine takes one `TBenchmark`
// by value or `const` (E0786 for none, another type, a `var` one, two). `[Skip]` may go with it;
// `[Setup]` / `[TearDown]` go on the methods around it, not on it (E0785), and a class with only
// benchmarks takes them (no E0787).
unit Bench_attr_test;

interface

uses
  Puy.Testing;

implementation

type
  TBenches = class
    [Setup]
    procedure Prepare;
    [TearDown]
    procedure Done;
    [Benchmark]
    procedure Measure(const B: TBenchmark);
    [Benchmark]
    [Setup]
    procedure Both(const B: TBenchmark);
  end;

procedure TBenches.Prepare;
begin
end;

procedure TBenches.Done;
begin
end;

procedure TBenches.Measure(const B: TBenchmark);
begin
end;

procedure TBenches.Both(const B: TBenchmark);
begin
end;

[Benchmark]
procedure ByValue(B: TBenchmark);
begin
end;

[Benchmark]
[Skip('slow')]
procedure Skipped(const B: TBenchmark);
begin
end;

[Benchmark]
procedure NoParam;
begin
end;

[Benchmark]
procedure WrongType(const B: Integer);
begin
end;

[Benchmark]
procedure ByVar(var B: TBenchmark);
begin
end;

[Benchmark]
procedure Two(const B: TBenchmark; X: Integer);
begin
end;

[Benchmark]
function Func(const B: TBenchmark): Integer;
begin
  Result := 0;
end;

[Benchmark]
[Test]
procedure AlsoTest(const B: TBenchmark);
begin
end;

[Benchmark(1)]
procedure WithArgs(const B: TBenchmark);
begin
end;

[Skip]
procedure SkipAlone;
begin
end;

end.
