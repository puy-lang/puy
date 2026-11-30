program WaitExceptions;

// The four exceptions of waits (docs/spec/stdlib/System.SysUtils/WaitExceptions.md) are declared
// in System.SysUtils right under Exception, and none inherits from another: `on E:
// ECanceledError` does not catch a timeout.

uses
  System.SysUtils;

procedure Check(E: Exception);
begin
  WriteLn(E.ClassName, ': ', E is Exception, ' ', E is ECanceledError, ' ', E is ETimeoutError,
    ' ', E is EInterrupted, ' ', E is EDeadlockError, ' ', E.ClassParent.ClassName);
end;

begin
  Check(ECanceledError.Create('c'));
  Check(ETimeoutError.Create('t'));
  Check(EInterrupted.Create('i'));
  Check(EDeadlockError.Create('d'));
  try
    try
      raise ETimeoutError.Create('late');
    except
      on E: ECanceledError do
        WriteLn('not reached');
    end;
  except
    on E: Exception do
      WriteLn('caught as Exception: ', E.ClassName, ': ', E.Message);
  end;
end.
