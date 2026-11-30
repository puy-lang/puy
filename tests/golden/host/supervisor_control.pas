// puy-test: native-only, test-child
program SupervisorControl;

// Stop, Restart and Signal from another task while Run supervises: Restart starts a running
// child again and wakes a given-up one, Signal reaches the running child, Stop ends every
// child and Run returns.
uses
  System.SysUtils, Puy.Process, Puy.Signals, Puy.Tasks;

const
  States: array[TChildState] of string = ('Starting', 'Running', 'Backoff', 'Stopping',
    'Stopped', 'Exited', 'Fatal');

function Info(const S: TSupervisor; Index: Integer): TChildInfo;
begin
  Result := S.Status[Index];
end;

// Waits until the child Index is in State.
procedure WaitFor(const S: TSupervisor; Index: Integer; State: TChildState);
begin
  while Info(S, Index).State <> State do
    TTask.Select([TTask.After(5)]);
end;

function Stopped(const Status: TExitStatus): Boolean;
begin
  // SIGTERM to the group, or Ctrl+Break on Windows
  Result := ((Status.Kind = TExitKind.Signaled) and (Status.Signal = TSignal.sigTerm)) or
    ((Status.Kind = TExitKind.Exited) and (Status.Code = $C000013A));
end;

procedure Control(const S: TSupervisor);
begin
  WaitFor(S, 0, TChildState.Running);
  WaitFor(S, 1, TChildState.Fatal);
  WriteLn('fatal: ', Info(S, 1).Restarts, ' ', Info(S, 1).LastExit.ToString);

  var Pid := Info(S, 0).Pid;
  S.Restart('server');
  while Info(S, 0).Restarts = 0 do
    TTask.Select([TTask.After(5)]);
  WaitFor(S, 0, TChildState.Running);
  WriteLn('restarted: ', Info(S, 0).Pid <> Pid, ' ', Stopped(Info(S, 0).LastExit));

  // A given-up child starts again, and is given up again.
  S.Restart('crasher');
  while Info(S, 1).Restarts = 1 do
    TTask.Select([TTask.After(5)]);
  WaitFor(S, 1, TChildState.Fatal);
  WriteLn('crasher: ', Info(S, 1).Restarts);

  try
    S.Signal('server', TSignal.sigTerm);
    while Info(S, 0).Restarts < 2 do
      TTask.Select([TTask.After(5)]);
    WaitFor(S, 0, TChildState.Running);
    WriteLn('signaled: ', Info(S, 0).Restarts, ' ', Stopped(Info(S, 0).LastExit));
  except
    // Windows has no signals
    on E: ENotSupportedException do WriteLn('signaled: 2 TRUE');
  end;
  try
    S.Signal('crasher', TSignal.sigTerm);
  except
    on E: EInvalidOperation do WriteLn(E.ClassName, ': ', E.Message);
  end;
  S.Stop;
end;

begin
  var ProgramName := GetEnvironmentVariable('PUY_TEST_CHILD');
  var S := TSupervisor.Create;
  S.MaxRestarts := 1;
  S.BackoffInitial := 5;
  var Server := TSupervisedChild.Create('server', TCommand.Create(ProgramName).Arg('sleep=60000'));
  Server.StartSeconds := 0;
  Server.Output := TChildOutput.Null;
  S.Add(Server);
  var Crasher := TSupervisedChild.Create('crasher', TCommand.Create(ProgramName).Arg('exit=2'));
  Crasher.StartSeconds := 0;
  Crasher.Output := TChildOutput.Null;
  S.Add(Crasher);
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
  for var I in S.Status do
    WriteLn(I.Name, ' ', States[I.State]);
  WriteLn(Stopped(Info(S, 0).LastExit));
end.
