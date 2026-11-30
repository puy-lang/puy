program TasksDeadlock;

// Deadlocks (docs/spec/tasks.md 9): a wait that would close a cycle of waits raises
// EDeadlockError in the task entering it only, the others wait on; a task waiting for itself is
// a cycle too. When no task can go on and nothing outside the isolate can wake one, every task
// waiting on another gets EDeadlockError at its wait (here a wait for any of several tasks, whose
// cycle the check at the wait does not see).

uses
  System.SysUtils, Puy.Tasks;

var
  A, B, Me, X, Y, Z: ITask;

procedure Report(const Who: string; E: Exception);
begin
  WriteLn(Who, ': ', E.ClassName, ': ', E.Message);
end;

begin
  A := TTask.Future(
    procedure
    begin
      TTask.Yield;
      try
        B.Wait;
      except
        on E: EDeadlockError do
          Report('a', E);
      end;
    end);
  B := TTask.Future(
    procedure
    begin
      A.Wait;
      WriteLn('b: a finished');
    end);
  B.Wait;

  Me := TTask.Future(
    procedure
    begin
      try
        Me.Wait;
      except
        on E: EDeadlockError do
          Report('me', E);
      end;
    end);
  Me.Wait;

  X := TTask.Future(
    procedure
    begin
      try
        TTask.WaitForAny([Y, Z]);
      except
        on E: EDeadlockError do
          Report('x', E);
      end;
    end);
  Y := TTask.Future(
    procedure
    begin
      try
        X.Wait;
      except
        on E: EDeadlockError do
          Report('y', E);
      end;
    end);
  Z := TTask.Future(
    procedure
    begin
      try
        X.Wait;
      except
        on E: EDeadlockError do
          Report('z', E);
      end;
    end);
  try
    X.Wait;
  except
    on E: EDeadlockError do
      Report('main', E);
  end;
  TTask.WaitForAll([X, Y, Z]);
  WriteLn('all finished');
end.
