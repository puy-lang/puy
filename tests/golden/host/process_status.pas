// puy-test: native-only, test-child
program ProcessStatus;

// Status inherits the standard streams, writes Input through a pipe and waits for the end.
uses
  System.SysUtils, Puy.Process;

begin
  var ProgramName := GetEnvironmentVariable('PUY_TEST_CHILD');
  var Status := TCommand.Create(ProgramName).Arg('exit=7').Status;
  WriteLn(Status.ToString);
  WriteLn(TCommand.Create(ProgramName).Arg('exit=0').Status.Success);
  // cat sees the end of its input once Input is written.
  WriteLn(TCommand.Create(ProgramName).Arg('cat').Input('').Status.Success);
  // An output pipe is closed before the wait, so the child is not blocked by it.
  TCommand.Create(ProgramName).Args(['spew=1048576', 'exit=0'])
    .Stdout(TStdio.Pipe).Stderr(TStdio.Pipe).Status;
  WriteLn('returned');
  try
    TCommand.Create(ProgramName).Input('x').Stdin(TStdio.Inherit).Status;
  except
    on E: EInvalidOperation do WriteLn(E.ClassName, ': ', E.Message);
  end;
end.
