// puy-test: test-ext, clock=0
program ExtSpawnCall;

// An extension starts a task that calls a Pascal callable value with ctx.spawn_call, and waits
// for its future (docs/spec/extensions.md 5.7). The task runs once the caller waits, and it may
// wait itself, which a callback of ctx.call may not. Its result, its arguments (a string made
// for the task) and its uncaught exception come back through the future; a wrong number of
// arguments is the future's failure.

uses
  System.SysUtils, Puy.Tasks, TestExt;

function Waits(X: Integer): Integer;
begin
  WriteLn('  task: ', X);
  Sleep(10);
  TTask.Yield;
  WriteLn('  task woke');
  Result := X * 2;
end;

begin
  WriteLn('spawn: ', SpawnApply(Waits, 21));

  // A callback of ctx.call cannot wait
  try
    Apply(Waits, 1);
  except
    on E: EInvalidOperation do
      WriteLn('call: ', E.ClassName, ': ', E.Message);
  end;

  // Both tasks start before the extension waits for the first
  WriteLn('both: ', SpawnApplyBoth(
    function(X: Integer): Integer
    begin
      WriteLn('  start ', X);
      TTask.Yield;
      WriteLn('  end ', X);
      Result := X * 10;
    end, 1, 2));

  WriteLn('string: ', SpawnApplyStr(
    function(const S: string): string
    begin
      TTask.Yield;
      Result := UpperCase(S) + '!';
    end, 'héllo'));

  try
    SpawnApply(
      function(X: Integer): Integer
      begin
        TTask.Yield;
        raise ETestError.CreateFmt('failed in the task with %d', [X]);
      end, 5);
  except
    on E: ETestError do
      WriteLn('exception: ', E.ClassName, ': ', E.Message);
  end;

  try
    SpawnApplyTwo(Waits);
  except
    on E: EArgumentException do
      WriteLn('arguments: ', E.ClassName, ': ', E.Message);
  end;

  // The task of a detached start can be waited for too
  WriteLn('detached: ', SpawnDetachedApply(Waits, 4));
end.
