// puy-test: native-only, test-child
program SupervisorKill;

// Kill ends a hung child's group at once and the supervisor handles the end as a crash: Always
// restarts it and counts it towards MaxRestarts until it is given up, Never leaves it Exited,
// and a Kill during the stop of Restart or Stop ends the wait for StopTimeout.
uses
  System.SysUtils, Puy.Process, Puy.Signals, Puy.Tasks;

const
  States: array[TChildState] of string = ('Starting', 'Running', 'Backoff', 'Stopping',
    'Stopped', 'Exited', 'Fatal');

var
  // How many times each child that ignores SIGTERM said it was ready
  HungReady, KeeperReady: Integer;

function Info(const S: TSupervisor; Index: Integer): TChildInfo;
begin
  Result := S.Status[Index];
end;

procedure Pause;
begin
  TTask.Select([TTask.After(5)]);
end;

// Waits until the child Index is in State.
procedure WaitFor(const S: TSupervisor; Index: Integer; State: TChildState);
begin
  while Info(S, Index).State <> State do
    Pause;
end;

// Waits until the hung child started for the Count-th time ignores SIGTERM.
procedure WaitHung(Count: Integer);
begin
  while HungReady < Count do
    Pause;
end;

function Killed(const Status: TExitStatus): Boolean;
begin
  // SIGKILL to the group, or the job ended on Windows
  Result := ((Status.Kind = TExitKind.Signaled) and (Status.Signal = TSignal.sigKill)) or
    ((Status.Kind = TExitKind.Exited) and (Status.Code = 1));
end;

procedure Show(const S: TSupervisor; Index: Integer; const What: string);
begin
  var I := Info(S, Index);
  WriteLn(What, ': ', I.Name, ' ', States[I.State], ' restarts=', I.Restarts, ' killed=',
    Killed(I.LastExit));
end;

// Kills the child Index while the stop of Restart or Stop waits for it (a child that cannot be
// sent Ctrl+Break on Windows is killed at once: there is no wait to end).
procedure KillWhileStopping(const S: TSupervisor; Index: Integer; const Done: TFunc<Boolean>);
begin
  while not Done() do
  begin
    if Info(S, Index).State = TChildState.Stopping then
      try
        S.Kill(Info(S, Index).Name);
      except
        // It ended meanwhile
        on E: EInvalidOperation do
        begin
        end;
      end;
    Pause;
  end;
end;

procedure Control(const S: TSupervisor);
begin
  WaitHung(1);
  WaitFor(S, 1, TChildState.Running);
  while KeeperReady < 1 do
    Pause;

  // A running child: killed, then restarted like one that crashed.
  var Pid := Info(S, 0).Pid;
  S.Kill('hung');
  WaitHung(2);
  WaitFor(S, 0, TChildState.Running);
  Show(S, 0, 'running');
  WriteLn('new pid: ', Info(S, 0).Pid <> Pid);

  // Restart waits StopTimeout (a minute) for a child that ignores SIGTERM: Kill ends the wait
  // and Restart starts it at once.
  S.Restart('hung');
  KillWhileStopping(S, 0, function: Boolean begin Result := Info(S, 0).Restarts >= 2; end);
  WaitHung(3);
  WaitFor(S, 0, TChildState.Running);
  Show(S, 0, 'restart');

  // Restart started the count of restarts again: two more kills restart it, the third gives it
  // up (MaxRestarts = 2).
  S.Kill('hung');
  WaitHung(4);
  S.Kill('hung');
  WaitHung(5);
  WaitFor(S, 0, TChildState.Running);
  Show(S, 0, 'limit');
  S.Kill('hung');
  WaitFor(S, 0, TChildState.Fatal);
  Show(S, 0, 'fatal');

  // Never: the killed child is left Exited.
  S.Kill('once');
  WaitFor(S, 1, TChildState.Exited);
  Show(S, 1, 'never');
  try
    S.Kill('once');
  except
    on E: EInvalidOperation do WriteLn(E.ClassName, ': ', E.Message);
  end;

  // Stop waits StopTimeout for the keeper, which ignores SIGTERM: Kill ends the wait and Run
  // returns.
  S.Stop;
  KillWhileStopping(S, 2, function: Boolean begin Result := Info(S, 2).State = TChildState.Stopped; end);
end;

function Child(const Name: string; const Command: TCommand; Policy: TRestartPolicy): TSupervisedChild;
begin
  Result := TSupervisedChild.Create(Name, Command);
  Result.Restart := Policy;
  Result.StartSeconds := 0;
  Result.StopTimeout := 60000;
  Result.Output := TChildOutput.Null;
end;

begin
  var ProgramName := GetEnvironmentVariable('PUY_TEST_CHILD');
  var S := TSupervisor.Create;
  S.MaxRestarts := 2;
  S.BackoffInitial := 5;
  var Hung := Child('hung', TCommand.Create(ProgramName).Arg('ignore-term').Arg('ready_sleep=60000'),
    TRestartPolicy.Always);
  Hung.Output := TChildOutput.Callback;
  Hung.OnLine :=
      procedure(Name: string; IsStderr: Boolean; Line: string)
      begin
        Inc(HungReady);
      end;
  S.Add(Hung);
  S.Add(Child('once', TCommand.Create(ProgramName).Arg('sleep=60000'), TRestartPolicy.Never));
  var Keeper := Child('keeper', TCommand.Create(ProgramName).Arg('ignore-term')
    .Arg('ready_sleep=60000'), TRestartPolicy.Always);
  Keeper.Output := TChildOutput.Callback;
  Keeper.OnLine :=
      procedure(Name: string; IsStderr: Boolean; Line: string)
      begin
        Inc(KeeperReady);
      end;
  S.Add(Keeper);
  try
    TTask.WithTimeout(30000,
      procedure
      begin
        var Controller := TTask.Future(procedure begin Control(S); end);
        S.Run;
        WriteLn('returned');
        Controller.Wait;
      end);
  except
    on E: Exception do WriteLn(E.ClassName, ': ', E.Message);
  end;
  Show(S, 2, 'stopped');
end.
