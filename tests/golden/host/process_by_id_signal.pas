// puy-test: native-only, test-child
program ProcessByIdSignal;

// POSIX sends named and raw signals to a process and to a group; Windows only kills, and says so
// before it looks at the signal.
uses
  System.SysUtils, Puy.Process, Puy.Signals;

procedure Check(const What: string; const Child: TChildProcess; const Send: TProc; Expected: TSignal);
begin
  try
    try
      Send;
      var Status := Child.Wait;
      WriteLn(What, ': ', (Status.Kind = TExitKind.Signaled) and (Status.Signal = Expected));
    except
      on E: ENotSupportedException do
        WriteLn(What, ': ', E.Message.EndsWith(' on Windows'));
    end;
  finally
    Child.Kill;
    Child.Wait;
  end;
end;

procedure CheckError(const Send: TProc; const Text: string);
begin
  try
    Send;
    WriteLn(False);
  except
    on E: EArgumentException do WriteLn(E.Message = Text);
    on E: EInOutError do WriteLn((E.ErrorKind = TIOErrorKind.ekNotFound) and (E.Message = Text));
    on E: ENotSupportedException do
      WriteLn(E.Message.EndsWith(': signals are not supported on Windows'));
  end;
end;

begin
  var Command := TCommand.Create(GetEnvironmentVariable('PUY_TEST_CHILD')).Arg('sleep=60000');
  var Child := Command.Spawn;
  var Process := TProcesses.Open(Child.Pid);
  Check('named', Child, procedure begin Process.SendSignal(TSignal.sigUsr1); end, TSignal.sigUsr1);
  Child := Command.Spawn;
  Process := TProcesses.Open(Child.Pid);
  Check('number', Child, procedure begin Process.SendSignal(15); end, TSignal.sigTerm);
  Child := Command.Spawn;
  Process := TProcesses.Open(Child.Pid);
  Check('terminate', Child, procedure begin Process.Terminate; end, TSignal.sigTerm);
  Command.NewProcessGroup;
  Child := Command.Spawn;
  Check('group', Child, procedure begin TProcesses.SignalGroup(Child.Pid, TSignal.sigTerm); end,
    TSignal.sigTerm);

  Child := Command.Spawn;
  Process := TProcesses.Open(Child.Pid);
  CheckError(procedure begin Process.SendSignal(TSignal.sigOther); end,
    'TProcess.SendSignal: sigOther has no signal number');
  CheckError(procedure begin Process.SendSignal(0); end,
    'TProcess.SendSignal: invalid signal number 0');
  CheckError(procedure begin Process.SendSignal(2147483647); end,
    'TProcess.SendSignal: invalid signal number 2147483647');
  CheckError(procedure begin TProcesses.SignalGroup(Child.Pid, TSignal.sigOther); end,
    'TProcesses.SignalGroup: sigOther has no signal number');
  CheckError(procedure begin TProcesses.SignalGroup(Child.Pid, 2147483647); end,
    'TProcesses.SignalGroup: invalid signal number 2147483647');
  CheckError(procedure begin TProcesses.SignalGroup(2147483647, 15); end,
    'cannot signal process group 2147483647: no process is in the group');
  Child.Kill;
  Child.Wait;
end.
