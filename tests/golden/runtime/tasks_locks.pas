// puy-test: clock=0
program TasksLocks;

// TMutex, TRwLock and TSemaphore (docs/spec/tasks.md 7.2): the order the waiters get the lock
// in, the errors of holding twice and of releasing without holding, an owner that finishes
// without releasing, a cycle through a lock (9.2), and a wait that meets its deadline.

uses
  System.SysUtils, Puy.Tasks;

procedure Show(E: Exception);
begin
  WriteLn(E.ClassName, ': ', E.Message);
end;

var
  M: TMutex;
  Counter: Integer;

procedure Add(const Name: string);
begin
  M.Acquire;
  try
    var C := Counter;
    TTask.Yield;          // another task runs, but cannot get in
    Counter := C + 1;
    WriteLn(Name, ' ', Counter);
  finally
    M.Release;
  end;
end;

begin
  M := TMutex.Create;
  // The waiters get the mutex in the order they came
  var A := TTask.Future(procedure begin Add('a'); Add('a') end);
  var B := TTask.Future(procedure begin Add('b'); Add('b') end);
  TTask.WaitForAll([A, B]);

  M.Acquire;
  try
    M.Acquire;
  except
    on E: EDeadlockError do Show(E);
  end;
  var Other := TTask.Future(procedure begin M.Release end);
  try
    Other.Wait;
  except
    on E: EInvalidOperation do Show(E);
  end;
  M.Release;

  // A wait for a lock meets the deadline of its scope, and leaves the queue
  M.Acquire;
  var Late := TTask.Future(
    procedure
    begin
      try
        TTask.WithTimeout(20, procedure begin M.Acquire end);
      except
        on E: ETimeoutError do Show(E);
      end;
    end);
  Sleep(100);             // not Late.Wait: waiting for it while holding M closes a cycle
  Late.Wait;
  M.Release;
  M.Acquire;
  M.Release;
  WriteLn('free again');

  // The owner finishes without releasing: the waiters and the later tasks get EDeadlockError
  var Gone := TMutex.Create;
  var Waiter: ITask := nil;
  var Holder := TTask.Future(
    procedure
    begin
      Gone.Acquire;
      Waiter := TTask.Future(procedure begin Gone.Acquire end);
      TTask.Yield;
    end);
  Holder.Wait;
  try
    Waiter.Wait;
  except
    on E: EDeadlockError do Show(E);
  end;
  try
    Gone.Acquire;
  except
    on E: EDeadlockError do Show(E);
  end;

  // A cycle through two mutexes: the task that would close it gets EDeadlockError
  var X := TMutex.Create;
  var Y := TMutex.Create;
  X.Acquire;
  var T := TTask.Future(
    procedure
    begin
      Y.Acquire;
      try
        X.Acquire;
        X.Release;
      finally
        Y.Release;
      end;
    end);
  TTask.Yield;
  try
    Y.Acquire;
  except
    on E: EDeadlockError do Show(E);
  end;
  X.Release;
  T.Wait;
  WriteLn('no cycle any more');

  // TRwLock: readers together, a writer alone; a reader that comes after a waiting writer waits
  var RW := TRwLock.Create;
  RW.AcquireRead;
  var R1 := TTask.Future(procedure begin RW.AcquireRead; WriteLn('reader 1 in'); RW.ReleaseRead end);
  TTask.Yield;
  var W1 := TTask.Future(procedure begin RW.AcquireWrite; WriteLn('writer in'); RW.ReleaseWrite end);
  var R2 := TTask.Future(procedure begin RW.AcquireRead; WriteLn('reader 2 in'); RW.ReleaseRead end);
  TTask.Yield;
  WriteLn('main releases');
  RW.ReleaseRead;
  TTask.WaitForAll([R1, W1, R2]);
  RW.AcquireWrite;
  try
    RW.AcquireRead;
  except
    on E: EDeadlockError do Show(E);
  end;
  RW.ReleaseWrite;
  try
    RW.ReleaseWrite;
  except
    on E: EInvalidOperation do Show(E);
  end;
  try
    RW.ReleaseRead;
  except
    on E: EInvalidOperation do Show(E);
  end;

  // TSemaphore: a count; any task may release
  var S := TSemaphore.Create(2);
  S.Acquire;
  S.Acquire;
  var S1 := TTask.Future(procedure begin S.Acquire; WriteLn('third in') end);
  TTask.Yield;
  TTask.Future(procedure begin S.Release end).Wait;
  S1.Wait;
  try
    TSemaphore.Create(-1);
  except
    on E: EArgumentOutOfRangeException do Show(E);
  end;
  try
    S.Acquire;
  except
    on E: EDeadlockError do Show(E);
  end;
end.
