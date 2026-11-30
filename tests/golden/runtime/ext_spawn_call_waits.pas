// puy-test: test-ext, clock=0, mono=0, mono-step=0
program ExtSpawnCallWaits;

// A task waiting for the future of a task an extension started with ctx.spawn_call waits for
// that task, not for something outside the isolate (docs/spec/extensions.md 5.7,
// docs/spec/tasks.md 9, 13): the virtual clock moves on to the started task's timer (a detached
// one's too), a wait of the started task for its caller closes a cycle, and a started task
// waiting for nothing that can come gets EDeadlockError. A call waiting for two tasks at once
// closes a cycle at a wait only when both lead back (a task met again on the way does not, so
// here neither wait sees one); the waits of the started tasks for the caller are found when
// nothing can run any more.

uses
  System.SysUtils, System.Diagnostics, Puy.Tasks, Puy.Isolates, Puy.Testing, TestExt;

var
  Caller: ITask;
  Ch: TChannel<Integer>;
  WaitFrom: Integer;

procedure Report(const Who: string; E: Exception);
begin
  WriteLn(Who, ': ', E.ClassName, ': ', E.Message);
end;

function SleepThen(X: Integer): Integer;
begin
  Sleep(1000);
  Result := X;
end;

function WaitCaller(X: Integer): Integer;
begin
  try
    Caller.Wait;
  except
    on E: EDeadlockError do
      Report('started', E);
  end;
  Result := X;
end;

function WaitCallerFrom(X: Integer): Integer;
begin
  if X >= WaitFrom then
  try
    Caller.Wait;
  except
    on E: EDeadlockError do
      Report('joined ' + IntToStr(X), E);
  end;
  Result := X;
end;

// Every task waiting on a token gets the EDeadlockError of no task able to run, the main task
// waiting for the caller too; it waits again
procedure AwaitCaller;
begin
  try
    Caller.Wait;
  except
    on E: EDeadlockError do
    begin
      Report('main', E);
      Caller.Wait;
    end;
  end;
end;

function ReceiveNothing(X: Integer): Integer;
begin
  try
    Result := Ch.Receive;
  except
    on E: EDeadlockError do
    begin
      Report('receiver', E);
      Result := X;
    end;
  end;
end;

begin
  // The virtual clock moves on to the timer of the started task
  TTestClock.Freeze;
  var SW := TStopwatch.StartNew;
  WriteLn('slept ', SpawnApply(SleepThen, 1), ' at ', SW.ElapsedMilliseconds);
  WriteLn('detached slept ', SpawnDetachedApply(SleepThen, 4), ' at ', SW.ElapsedMilliseconds);

  // The started task waits for the task waiting for it: a cycle
  Caller := TTask.Future(
    procedure
    begin
      WriteLn('caller got ', SpawnApply(WaitCaller, 2));
    end);
  Caller.Wait;

  // Waiting for two tasks at once: one of them waits for the caller, the other finishes
  WaitFrom := 6;
  Caller := TTask.Future(
    procedure
    begin
      WriteLn('caller joined ', SpawnApplyJoin(WaitCallerFrom, 5, 6));
    end);
  AwaitCaller;

  // Both wait for the caller
  WaitFrom := 7;
  Caller := TTask.Future(
    procedure
    begin
      WriteLn('caller joined ', SpawnApplyJoin(WaitCallerFrom, 7, 8));
    end);
  AwaitCaller;

  // Nothing can wake the started task
  Ch := TChannel<Integer>.Create;
  WriteLn('main got ', SpawnApply(ReceiveNothing, 3));
end.
