// puy-test: test-ext, clock=0
program ExtDropInPollLog;

// A call that wrote a record of the log and let go of an instance in its poll: the handler of the
// log runs in the task of the call, but the destructor in one of its own, so that its Sleep does
// not keep the call waiting (docs/spec/extensions.md 5.4).

uses
  System.SysUtils, System.Diagnostics, Puy.Logging, Puy.Tasks, TestExt;

type
  TProbe = class(TRefObject)
    destructor Destroy; override;
  end;

  THandler = class(TInterfacedObject, ILogHandler)
    function Enabled(Level: TLogLevel; const Logger: string): Boolean;
    procedure Handle(const Rec: TLogRecord);
  end;

var
  Watch: TStopwatch;

destructor TProbe.Destroy;
begin
  EndWait;
  Sleep(20);
  WriteLn(Watch.ElapsedMilliseconds, ' destroyed');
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

function THandler.Enabled(Level: TLogLevel; const Logger: string): Boolean;
begin
  Result := True;
end;

procedure THandler.Handle(const Rec: TLogRecord);
begin
  WriteLn('handler: ', Rec.Message);
end;

begin
  Watch := TStopwatch.StartNew;
  TLog.SetHandler(THandler.Create);
  Keep;
  // Its result is not shown: whether EndWait was called by the next poll depends on when that comes,
  // which is at once after the record for an extension linked in, but not for a shared library
  LogAndDropFunc(1);
  WriteLn(Watch.ElapsedMilliseconds, ' returned');
  Sleep(50);
end.
