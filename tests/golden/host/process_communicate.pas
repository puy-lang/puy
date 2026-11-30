// puy-test: native-only, test-child, clock=0
program ProcessCommunicate;

// Communicate reads only the pipes, and a canceled Output or Communicate kills the child.
uses
  System.Classes, System.SysUtils, Puy.Process, Puy.Signals, Puy.Tasks;

function Killed(const Status: TExitStatus): Boolean;
begin
  Result := ((Status.Kind = TExitKind.Signaled) and (Status.Signal = TSignal.sigKill)) or
    ((Status.Kind = TExitKind.Exited) and (Status.Code = 1));
end;

begin
  var ProgramName := GetEnvironmentVariable('PUY_TEST_CHILD');
  var Child := TCommand.Create(ProgramName).Args(['out=one', 'err=two'])
    .Stdout(TStdio.Pipe).Spawn;
  var Output := Child.Communicate;
  WriteLn(Output.Status.Success, ' ', Output.StdoutText.Trim, ' ', Length(Output.Stderr));
  // The first call closed the pipes, so a second one fails on them.
  try
    Child.Communicate;
  except
    on E: EStreamError do WriteLn(E.ClassName, ': ', E.Message);
  end;

  // Part of the output read before Communicate is not in its result.
  Child := TCommand.Create(ProgramName).Args(['out=first', 'cat'])
    .Stdin(TStdio.Pipe).Stdout(TStdio.Pipe).Spawn;
  var Reader := TStreamReader.Create(Child.Stdout);
  WriteLn(Reader.ReadLine);
  Output := Child.Communicate(TEncoding.UTF8.GetBytes('rest'));
  WriteLn(Output.StdoutText);

  Child := TCommand.Create(ProgramName).Arg('exit=0').Spawn;
  try
    var One: TBytes;
    SetLength(One, 1);
    Child.Communicate(One);
  except
    on E: EInvalidOperation do WriteLn(E.ClassName, ': ', E.Message);
  end;
  WriteLn(Child.Wait.Success);

  Child := TCommand.Create(ProgramName).Arg('sleep=60000').Stdout(TStdio.Pipe).Spawn;
  try
    TTask.WithTimeout(50, procedure begin Child.Communicate; end);
  except
    on E: ETimeoutError do WriteLn(E.ClassName);
  end;
  WriteLn(Killed(Child.Wait));

  // Communicate closes the standard input, so the child sleeps after cat to outlive it.
  Child := TCommand.Create(ProgramName).Args(['cat', 'sleep=60000']).Stdin(TStdio.Pipe).Stdout(TStdio.Pipe).Spawn;
  var Task := TTask.Future(procedure begin Child.Communicate; end);
  Task.Cancel;
  try
    Task.Wait;
  except
    on E: ECanceledError do WriteLn(E.ClassName);
  end;
  WriteLn(Killed(Child.Wait));

  try
    TTask.WithTimeout(50,
      procedure
      begin
        TCommand.Create(ProgramName).Arg('sleep=60000').Output;
      end);
  except
    on E: ETimeoutError do WriteLn('Output: ', E.ClassName);
  end;
  try
    TTask.WithTimeout(50,
      procedure
      begin
        TCommand.Create(ProgramName).Arg('sleep=60000').Status;
      end);
  except
    on E: ETimeoutError do WriteLn('Status: ', E.ClassName);
  end;
end.
