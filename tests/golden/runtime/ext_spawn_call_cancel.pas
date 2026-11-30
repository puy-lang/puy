// puy-test: test-ext, clock=0
program ExtSpawnCallCancel;

// A task started with ctx.spawn_call inherits the deadlines and the cancellation of the task that
// called the extension, and dropping its future cancels it; a task started with
// ctx.spawn_detached inherits neither and runs on when its future is dropped
// (docs/spec/extensions.md 5.7). A task canceled is not warned of (W0030); the ETimeoutError of
// the task whose future was kept, never read, is when the future is dropped.

uses
  System.SysUtils, Puy.Tasks, TestExt;

function Sleeper(X: Integer): Integer;
begin
  try
    Sleep(10000);
  except
    on E: Exception do
    begin
      WriteLn('  task ', X, ': ', E.ClassName);
      raise;
    end;
  end;
  Result := X;
end;

procedure SleeperProc(X: Integer);
begin
  Sleeper(X);
end;

begin
  // The caller's deadline reaches the task (its future kept, so no drop cancels it)
  try
    TTask.WithTimeout(50,
      procedure
      begin
        SpawnKept(SleeperProc, 0);
        Sleep(10000);
      end);
  except
    on E: ETimeoutError do
      WriteLn('deadline: caller ', E.ClassName);
  end;
  TTask.Yield;
  DropKept;

  // The caller's deadline drops the future of the call it waits in, which cancels the task
  try
    TTask.WithTimeout(50,
      procedure
      begin
        SpawnApply(Sleeper, 1);
      end);
  except
    on E: ETimeoutError do
      WriteLn('deadline: ', E.ClassName);
  end;

  // The caller canceled
  var T := TTask.Future(
    procedure
    begin
      try
        SpawnApply(Sleeper, 2);
      except
        on E: Exception do
          WriteLn('  caller: ', E.ClassName);
      end;
    end);
  TTask.Yield;
  TTask.Yield;
  T.Cancel;
  T.Wait;
  WriteLn('canceled');

  // The future dropped at once
  SpawnAndDrop(
    procedure(X: Integer)
    begin
      try
        Sleep(10000);
        WriteLn('  not reached');
      except
        on E: ECanceledError do
          WriteLn('  dropped task ', X, ': ', E.ClassName);
      end;
    end, 3);
  Sleep(10);

  // Detached: the caller's deadline does not reach it, and it runs on without its future
  try
    TTask.WithTimeout(50,
      procedure
      begin
        SpawnDetachedProc(
          procedure(X: Integer)
          begin
            Sleep(100);
            WriteLn('  detached task ', X, ' done');
          end, 4);
        Sleep(10000);
      end);
  except
    on E: ETimeoutError do
      WriteLn('detached: caller ', E.ClassName);
  end;
  Sleep(200);
  WriteLn('main ends');
end.
