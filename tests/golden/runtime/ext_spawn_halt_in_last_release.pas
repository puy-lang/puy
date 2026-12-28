// puy-test: test-ext, clock=0
program ExtSpawnHaltInLastRelease;

// Halt in a destructor that the end of a task runs (the closure an extension started
// it with held the last reference): every other task is canceled and runs its finally blocks, the program task among
// them (docs/spec/tasks.md 8.2).

uses
  System.SysUtils, Puy.Tasks, TestExt;

type
  TProbe = class(TRefObject)
    destructor Destroy; override;
  end;

destructor TProbe.Destroy;
begin
  WriteLn('destroying');
  Halt(3);
end;

procedure Start;
begin
  var P := TProbe.Create;
  SpawnDetachedProc(
    procedure(X: Integer)
    begin
      WriteLn('task runs: ', P <> nil);
    end, 0);
end;

procedure Other;
begin
  try
    Sleep(1000);
    WriteLn('not reached');
  finally
    WriteLn('finally of another task');
  end;
end;

begin
  TTask.Detached(Other);
  TTask.Yield;
  Start;
  try
    Sleep(500);
    WriteLn('not reached');
  finally
    WriteLn('finally of the program');
  end;
end.
