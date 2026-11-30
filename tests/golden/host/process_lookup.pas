// puy-test: native-only, test-child
program ProcessLookup;

// Lookup uses PATH from the child's environment and reports a stable error if absent.
uses
  System.SysUtils, Puy.Process;

procedure Missing(Command: TCommand);
begin
  try
    Command.Spawn;
  except
    on E: EInOutError do WriteLn(E.ClassName, ' ', E.ErrorKind, ': ', E.Message);
  end;
end;

begin
  var Dir := GetEnvironmentVariable('PUY_TEST_CHILD_DIR');
  var Child := TCommand.Create('puy-test-child').Env('PATH', Dir).Arg('exit=0').Spawn;
  WriteLn(Child.Wait.Success);
  Missing(TCommand.Create('puy-test-child'));
  var Command := TCommand.Create('puy-no-such-program').Env('PATH', Dir);
  Missing(Command);
end.
