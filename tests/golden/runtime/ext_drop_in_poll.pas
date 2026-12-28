// puy-test: test-ext, clock=0
program ExtDropInPoll;

// What an extension lets go of in a poll that is not done is handled right after the poll, with no
// other task to run (docs/spec/extensions.md 5.4, 5.7): the task of a dropped future is canceled,
// and its clean-up may wait and call the extension; the last reference to an instance runs its
// destructor, in a task of its own. EndWait tells the waiting function, which returns False when
// nothing ran by the time it is polled again.

uses
  System.SysUtils, System.Diagnostics, Puy.Tasks, TestExt;

type
  TProbe = class(TRefObject)
    Name: string;
    destructor Destroy; override;
  end;

var
  Watch: TStopwatch;

procedure Say(const S: string);
begin
  WriteLn(Watch.ElapsedMilliseconds, ' ', S);
end;

destructor TProbe.Destroy;
begin
  Say('  destroying ' + Name);
  if Name = 'waiting' then
    Sleep(20);
  if Name <> 'silent' then
    EndWait;
  Say('  destroyed ' + Name);
  if Name = 'raising' then
    raise Exception.Create('from a destructor');
  inherited;
end;

procedure Keep(const Name: string);
begin
  var P := TProbe.Create;
  P.Name := Name;
  KeepFunc(
    function(X: Integer): Integer
    begin
      Result := X + Length(P.Name);
    end);
end;

procedure Sleeper(X: Integer);
begin
  try
    try
      Sleep(10000);
    finally
      Say('  clean-up of ' + IntToStr(X));
      Sleep(10);
      WriteLn('  the extension: ', SpawnDetachedApply(
        function(Y: Integer): Integer
        begin
          Sleep(5);
          Result := Y + 1;
        end, X));
      EndWait;
    end;
  except
    on E: ECanceledError do
      Say('  task ' + IntToStr(X) + ': ' + E.ClassName);
  end;
end;

begin
  Watch := TStopwatch.StartNew;

  // The task has run and sleeps when its future is dropped
  WriteLn('canceled: ', DropTaskInPoll(Sleeper, 1, 2));
  // Dropped in the first poll, inside the call: the task has not run yet
  WriteLn('canceled: ', DropTaskInPoll(Sleeper, 2, 1));

  // A task whose own future is dropped by the call it waits for
  SpawnKept(
    procedure(X: Integer)
    begin
      try
        DropKeptInPoll(2);
        WriteLn('  not reached');
      except
        on E: ECanceledError do
          Say('  its own future: ' + E.ClassName);
      end;
    end, 0);
  Sleep(10);

  // References, in the first poll and in a later one
  for var At := 1 to 2 do
  begin
    Keep('plain');
    WriteLn('destroyed: ', DropFuncInPoll(At));
    Keep('waiting');
    WriteLn('destroyed: ', DropFuncInPoll(At));
    Sleep(1);
    // Nobody is there to catch the exception: it is dropped
    Keep('raising');
    WriteLn('destroyed: ', DropFuncInPoll(At));
  end;

  // An abandoned call lets go of it while the program sleeps: before the sleep is over
  Keep('silent');
  try
    TTask.WithTimeout(10,
      procedure
      begin
        HoldFuncAbandoned;
      end);
  except
    on E: ETimeoutError do
      Say('abandoned');
  end;
  Sleep(100);
  Say('main ends');
end.
