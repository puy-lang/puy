// puy-test: test-ext
program ExtCallbackRestoresHostInline;

// Starting a task in a nested Pascal callback must leave inline I/O available to its caller.
uses
  Puy.Tasks, TestExt, TestExt.Host;

begin
  WriteLn(Apply(function(X: Integer): Integer
    begin
      Result := Ord(ApplyThenReadInline(function(Y: Integer): Integer
        begin
          TTask.Detached(procedure begin end);
          Result := Y;
        end, X));
    end, 1));
end.
