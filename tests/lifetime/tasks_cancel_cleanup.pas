// puy-test: clock=0
program TasksCancelCleanup;

// The clean-up of a cancel exception can wait (docs/spec/tasks.md 5.3): a destructor run by
// unwinding a timeout or a cancellation waits normally, and what the task held is let go of. A
// destructor run after the task swallowed the exception is not part of the clean-up: its wait
// raises again, and the exception it lets out is recorded as usual.

uses
  System.SysUtils, Puy.Tasks;

type
  TPausing = class(TRefObject)
    Name: string;
    constructor Create(const AName: string);
    destructor Destroy; override;
  end;

constructor TPausing.Create(const AName: string);
begin
  inherited Create;
  Name := AName;
end;

destructor TPausing.Destroy;
begin
  try
    Sleep(10);
    WriteLn('destroy ', Name, ' after a wait');
  except
    on E: Exception do
      WriteLn('destroy ', Name, ': ', E.ClassName);
  end;
  inherited Destroy;
end;

procedure Hold(const Name: string);
var
  P: TPausing;
begin
  P := TPausing.Create(Name);
  Sleep(1000);
  WriteLn('not reached ', P.Name);
end;

begin
  // Unwinding a timeout: the destructor of the local waits
  try
    TTask.WithTimeout(100,
      procedure
      begin
        Hold('timeout');
      end);
  except
    on E: ETimeoutError do
      WriteLn('caught ', E.ClassName);
  end;

  // Unwinding a cancellation in a task
  var T := TTask.Future(
    procedure
    begin
      Hold('canceled');
    end);
  TTask.Yield;
  T.Cancel;
  try
    T.Wait;
  except
    on E: ECanceledError do
      WriteLn('caught ', E.ClassName);
  end;

  // Swallowed first: a value let go of afterwards in the scope is not part of the clean-up
  try
    TTask.WithTimeout(100,
      procedure
      begin
        var Q := TPausing.Create('after swallowing');
        try
          Sleep(1000);
        except
          on E: ETimeoutError do
            WriteLn('swallowed ', E.ClassName);
        end;
        Q := nil;
      end);
  except
    on E: ETimeoutError do
      WriteLn('not reached');
  end;
  WriteLn('done');
end.
