// puy-test: test-ext, clock=0, mono=0, mono-step=0
program ExtTasks;

// An extension starts tasks from the future its function returned (ctx.tasks;
// docs/spec/extensions.md 5.7): they count as started by the call, so the virtual clock moves on
// to their timers and a cycle is found, they inherit the deadline of the caller, and dropping
// their future cancels them. A call that was abandoned starts none.

uses
  System.SysUtils, System.Diagnostics, Puy.Tasks, Puy.Testing, TestExt;

var
  Caller: ITask;

procedure Report(const Who: string; E: Exception);
begin
  WriteLn(Who, ': ', E.ClassName, ': ', E.Message);
end;

function SleepThenAdd(X: Integer): Integer;
begin
  Sleep(1000);
  Result := X + 1;
end;

function YieldThenAdd(X: Integer): Integer;
begin
  TTask.Yield;
  Result := X + 1;
end;

function FailAtThree(X: Integer): Integer;
begin
  Sleep(1);
  if X = 3 then
    raise EArgumentException.Create('three');
  Result := X + 1;
end;

function WaitCallerAtTwo(X: Integer): Integer;
begin
  Sleep(1);
  if X = 2 then
  try
    Caller.Wait;
  except
    on E: EDeadlockError do
      Report('second', E);
  end;
  Result := X + 1;
end;

function Tell(X: Integer): Integer;
begin
  WriteLn('started ', X);
  Sleep(10);
  WriteLn('ended ', X);
  Result := X;
end;

begin
  TTestClock.Freeze;
  var SW := TStopwatch.StartNew;
  WriteLn('chain ', SpawnChain(SleepThenAdd, 0, 3), ' at ', SW.ElapsedMilliseconds);

  try
    WriteLn(SpawnChain(FailAtThree, 1, 5));
  except
    on E: EArgumentException do
      Report('chain', E);
  end;

  // The second task waits for the task that waits for it
  Caller := TTask.Future(
    procedure
    begin
      WriteLn('caller got ', SpawnChain(WaitCallerAtTwo, 1, 2));
    end);
  Caller.Wait;

  // The deadline comes while the second task runs
  SW := TStopwatch.StartNew;
  try
    TTask.WithTimeout(1500,
      procedure
      begin
        SpawnChain(SleepThenAdd, 0, 3);
      end);
  except
    on E: Exception do
      WriteLn(E.ClassName, ' at ', SW.ElapsedMilliseconds);
  end;

  // One canceled before it starts, a detached one, and one that cannot start
  try
    SpawnLaterAndDrop(Tell, 1);
  except
    on E: EArgumentException do
      Report('two arguments', E);
  end;
  Sleep(100);

  SpawnInOrder(
    procedure(X: Integer)
    begin
      WriteLn('in order ', X);
    end);
  Sleep(1);

  // Counts as a wait for something outside, so the clock would not move on to a timer
  WriteLn('own waker ', SpawnApplyOwnWaker(YieldThenAdd, 7));

  // Abandoned while the first task runs, which ends; the second does not start
  try
    TTask.WithTimeout(500,
      procedure
      begin
        SpawnChainDetach(SleepThenAdd, 0, 2);
      end);
  except
    on E: Exception do
      WriteLn(E.ClassName);
  end;
  Sleep(5000);
  WriteLn(ChainReport);
end.
