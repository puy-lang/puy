// puy-test: native-only, test-child
program SupervisorRestart;

// The restart policies: Always restarts until the limit and gives the child up, OnFailure
// leaves a child that succeeded, Never leaves a child that failed, a child that cannot start is
// given up, and Run raises ESupervisorError once every child is given up or exited.
uses
  System.SysUtils, Puy.Process, Puy.Tasks;

const
  States: array[TChildState] of string = ('Starting', 'Running', 'Backoff', 'Stopping',
    'Stopped', 'Exited', 'Fatal');

procedure Show(const S: TSupervisor);
begin
  for var Info in S.Status do
    WriteLn(Info.Name, ' ', States[Info.State], ' restarts=', Info.Restarts, ' ',
      Info.LastExit.ToString, ' pid=', Info.Pid <> 0);
end;

function Child(const Name: string; const Command: TCommand; Policy: TRestartPolicy): TSupervisedChild;
begin
  Result := TSupervisedChild.Create(Name, Command);
  Result.Restart := Policy;
  Result.StartSeconds := 0;
  Result.Output := TChildOutput.Null;
end;

begin
  var ProgramName := GetEnvironmentVariable('PUY_TEST_CHILD');
  var Defaults := TSupervisedChild.Create('x', TCommand.Create(ProgramName));
  WriteLn(Ord(Defaults.Restart), ' ', Defaults.StopTimeout, ' ', Defaults.StartSeconds, ' ',
    Ord(Defaults.Output));

  var S := TSupervisor.Create;
  WriteLn(S.MaxRestarts, ' ', S.RestartPeriod, ' ', S.BackoffInitial, ' ', S.BackoffMax, ' ',
    S.HandleSignals);
  S.BackoffInitial := 5;
  S.BackoffMax := 20;
  S.MaxRestarts := 3;
  S.Add(Child('always', TCommand.Create(ProgramName).Arg('exit=3'), TRestartPolicy.Always));
  S.Add(Child('on-failure', TCommand.Create(ProgramName).Arg('exit=0'), TRestartPolicy.OnFailure));
  S.Add(Child('never', TCommand.Create(ProgramName).Arg('exit=4'), TRestartPolicy.Never));
  S.Add(Child('missing', TCommand.Create('puy-no-such-program')
    .Env('PATH', GetEnvironmentVariable('PUY_TEST_CHILD_DIR')), TRestartPolicy.Never));
  Show(S);
  try
    TTask.WithTimeout(20000, procedure begin S.Run; end);
    WriteLn('returned');
  except
    on E: Exception do WriteLn(E.ClassName, ': ', E.Message);
  end;
  Show(S);

  // Only exited children: Run returns without an exception.
  S := TSupervisor.Create;
  S.Add(Child('done', TCommand.Create(ProgramName).Arg('exit=0'), TRestartPolicy.OnFailure));
  S.Add(Child('failed', TCommand.Create(ProgramName).Arg('exit=1'), TRestartPolicy.Never));
  S.Run;
  WriteLn('returned');
  Show(S);

  // Nothing to supervise.
  TSupervisor.Create.Run;
  WriteLn('empty returned');
end.
