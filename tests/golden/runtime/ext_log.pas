// puy-test: test-ext
program ExtLog;

// The records an extension writes with `ctx.log` (docs/spec/extensions.md 5.10), in a program
// without a handler: to the writer of the log, with the levels of the settings, before the result
// of the function gets to Pascal and before a callback runs.
uses
  System.SysUtils, TestExt;

begin
  LogFields('a b');
  WriteLn(LogIsEnabled(1, 'test'), ' ', LogIsEnabled(2, 'test'));
  WriteLn(LogTwice(7));
  try
    LogTwice(-1);
  except
    on E: ETestError do
      WriteLn(E.Message);
  end;
  WriteLn(LogAround(function(X: Integer): Integer
    begin
      LogFields('inner');
      Result := X + 1;
    end));
  WriteLn(LogThenWait(5));
end.
