program Multicore;

// Run an isolate on each available core and a group of lightweight tasks in each isolate.
// Each isolate has its own heap. The channels are shared, and job and result values are
// copied between heaps. While one task waits in Sleep to simulate I/O, another task in the
// same isolate can count primes.

uses
  Puy.Isolates,
  Puy.Platform,
  Puy.Tasks,
  System.SysUtils;

const
  JobCount = 48;
  TasksPerIsolate = 8;
  NumbersPerJob = 250;

type
  TJob = record
    Number: Integer;
    Low, High: Integer;
  end;

  TJobResult = record
    JobNumber: Integer;
    IsolateNumber: Integer;
    Primes: Integer;
  end;

function IsPrime(N: Integer): Boolean;
begin
  if N < 2 then
    Exit(False);
  var D := 2;
  while D * D <= N do
  begin
    if N mod D = 0 then
      Exit(False);
    Inc(D);
  end;
  Result := True;
end;

function CountPrimes(const Job: TJob): Integer;
begin
  Result := 0;
  for var N := Job.Low to Job.High do
    if IsPrime(N) then
      Inc(Result);
end;

procedure RunWorkers(Jobs: TChannel<TJob>; Results: TChannel<TJobResult>);
begin
  TTask.Group(
    procedure(G: TTaskGroup)
    begin
      for var Worker := 1 to TasksPerIsolate do
        G.Future(
          procedure
          begin
            // Each task takes the next available job until the queue is closed and drained.
            for var Job in Jobs do
            begin
              var R := Default(TJobResult);
              R.JobNumber := Job.Number;
              R.IsolateNumber := TIsolate.Number;
              // CountPrimes never waits, so no other task in this isolate runs until it
              // returns. Put CPU-bound work in separate isolates as this example does; a task
              // that runs a long loop itself should call TTask.Yield between chunks.
              R.Primes := CountPrimes(Job);
              Sleep(2);
              Results.Send(R);
            end;
          end
        );
    end
  );
end;

procedure RunMulticore;
begin
  var IsolateCount := TCapabilities.ParallelThreads;
  if IsolateCount < 1 then
    IsolateCount := 1;

  var Jobs := TChannel<TJob>.Create(TasksPerIsolate);
  var Results := TChannel<TJobResult>.Create(TasksPerIsolate);
  var Isolates: TArray<ITask>;
  SetLength(Isolates, IsolateCount);
  for var I := 0 to High(Isolates) do
    Isolates[I] := TIsolate.Run(
      procedure
      begin
        RunWorkers(Jobs, Results);
      end
    );

  // Produce jobs in a separate task so the main task can keep receiving results.
  var Producer := TTask.Future(
    procedure
    begin
      for var I := 1 to JobCount do
      begin
        var Job := Default(TJob);
        Job.Number := I;
        Job.Low := (I - 1) * NumbersPerJob + 1;
        Job.High := I * NumbersPerJob;
        Jobs.Send(Job);
      end;
      Jobs.Close;
    end
  );

  var JobsPerIsolate: TArray<Integer>;
  SetLength(JobsPerIsolate, IsolateCount);
  var TotalPrimes := 0;
  // Results can arrive in any order. There is exactly one result for each submitted job.
  for var I := 1 to JobCount do
  begin
    var R := Results.Receive;
    Inc(TotalPrimes, R.Primes);
    // These workers are the only child isolates, numbered from 1 in start order.
    Inc(JobsPerIsolate[R.IsolateNumber - 1]);
  end;
  Producer.Wait;
  for var Isolate in Isolates do
    Isolate.Wait;

  WriteLn('isolates: ', IsolateCount);
  WriteLn('tasks per isolate: ', TasksPerIsolate);
  WriteLn('jobs: ', JobCount);
  WriteLn('total primes: ', TotalPrimes);
  for var I := 0 to High(JobsPerIsolate) do
    WriteLn('isolate ', I + 1, ': ', JobsPerIsolate[I], ' jobs');
end;

begin
  if TCapabilities.Isolates then
    RunMulticore
  else
    WriteLn('isolates are not available on this host');
end.
