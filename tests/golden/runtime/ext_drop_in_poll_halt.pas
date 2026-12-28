// puy-test: test-ext, clock=0
program ExtDropInPollHalt;

// Halt in a destructor that runs in a task of its own, since an extension let go of the instance in
// a poll: as in any other task, every task is canceled and runs its finally blocks, the program
// task among them (docs/spec/extensions.md 5.4, tasks.md 8.2).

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

procedure Keep;
begin
  var P := TProbe.Create;
  KeepFunc(
    function(X: Integer): Integer
    begin
      Result := X + Ord(P <> nil);
    end);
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
  Keep;
  try
    DropFuncInPoll(2);
    WriteLn('not reached');
  finally
    WriteLn('finally of the program');
  end;
end.
