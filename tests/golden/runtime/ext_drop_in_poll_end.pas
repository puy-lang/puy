// puy-test: test-ext, clock=0
program ExtDropInPollEnd;

// A destructor in a task of its own that still waits when the program ends is canceled as any other
// task is, and the program waits for it to end (docs/spec/extensions.md 5.4, tasks.md 8.1).

uses
  System.SysUtils, TestExt;

type
  TProbe = class(TRefObject)
    destructor Destroy; override;
  end;

destructor TProbe.Destroy;
begin
  EndWait;
  try
    Sleep(1000);
    WriteLn('not reached');
  except
    on E: ECanceledError do
      WriteLn('destructor: ', E.ClassName);
  end;
  inherited;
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

begin
  Keep;
  WriteLn(DropFuncInPoll(2));
  WriteLn('main ends');
end.
