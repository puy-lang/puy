// puy-test: test-ext
program ExtCallbackTaskUpdatesInline;

// A task started by a nested extension must be considered after the callback returns.
uses
  TestExt, TestExt.Host;

begin
  Apply(function(X: Integer): Integer
    begin
      SpawnDetachedProc(procedure(Y: Integer)
        begin
          WriteLn(Y);
        end, X);
      Result := X;
    end, 43);
  WriteLn(InlineOrLater(43));
end.
