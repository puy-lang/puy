program Processes;

// Child processes with Puy.Process. The children are Puy itself, started from
// GetExecutablePath with `-e '<statements>'`, so the example runs the same on every OS:
// collecting a child's output and exit status, feeding its standard input, a failing child and
// ECommandFailed, a pipe from one child into another, stopping a long-running child, and a
// TSupervisor that restarts a child that keeps failing until it gives the child up.

uses
  Puy.OS,
  Puy.Platform,
  Puy.Process,
  Puy.Tasks,
  System.SysUtils;

var
  PuyPath: string;

// A command that runs the given statements in a new Puy process.
function Puy(const Statements: string): TCommand;
begin
  Result := TCommand.Create(PuyPath).Args(['-e', Statements]);
end;

procedure OutputAndStatus;
begin
  // Output starts the child, collects stdout and stderr, and waits for it to exit.
  var R := Puy('WriteLn(''hello from a child''); WriteLn(ErrOutput, ''a note on stderr'')').Output;
  WriteLn('stdout: ', R.StdoutText.Trim);
  WriteLn('stderr: ', R.StderrText.Trim);
  WriteLn('status: ', R.Status.ToString, ', success ', R.Status.Success);

  // Input becomes the child's standard input.
  R := Puy(
    'uses System.SysUtils; var S: string; ' +
        'while not Eof do begin ReadLn(S); WriteLn(UpperCase(S)) end'
  ).Input('apple'#10'bread'#10).Output;
  WriteLn('shouted: ', R.StdoutText.Trim.Replace(#13, '').Replace(#10, ', '));

  // A child that fails: Output(False) returns its status, Output raises ECommandFailed.
  R := Puy('Halt(3)').Output(False);
  WriteLn('exit code: ', R.Status.Code, ', success ', R.Status.Success);
  try
    Puy('Halt(4)').Output;
  except
    on E: ECommandFailed do
      WriteLn('ECommandFailed: exit code ', E.Status.Code);
  end;
end;

procedure PipeAndStop;
begin
  // The first child's stdout is the second child's stdin, as in `a | b` in a shell.
  var Numbers := Puy('for var I := 1 to 5 do WriteLn(I * I)').Stdout(TStdio.Pipe).Spawn;
  try
    var Total := Puy(
      'uses System.SysUtils; var S: string; var T := 0; ' +
          'while not Eof do begin ReadLn(S); T := T + StrToInt(S) end; WriteLn(T)'
    ).Stdin(TStdio.FromChild(Numbers)).Output;
    WriteLn('sum of squares: ', Total.StdoutText.Trim);
  finally
    // Always collect the first child, even when the second one fails.
    Numbers.Wait;
  end;

  // A child that would run for a minute: Terminate asks it to stop and Wait collects it.
  var Slow := Puy('uses System.SysUtils; Sleep(60000)').Spawn;
  WriteLn('slow child running: ', Slow.Pid <> 0);
  Slow.Terminate;
  WriteLn('slow child stopped, success ', Slow.Wait.Success);
end;

procedure Supervise;
begin
  var S := TSupervisor.Create;
  // Keep the example short: restart quickly, and give a child up after two restarts.
  S.MaxRestarts := 2;
  S.BackoffInitial := 10;
  S.BackoffMax := 50;
  S.HandleSignals := False;

  // Each line a child writes comes to OnLine with the child's name.
  var Lines: TProc<string, Boolean, string> :=
      procedure(Name: string; IsStderr: Boolean; Line: string)
      begin
        WriteLn('  [', Name, '] ', Line);
      end;

  var Worker := TSupervisedChild.Create('worker', Puy('WriteLn(''work done'')'));
  Worker.Restart := TRestartPolicy.OnFailure;
  Worker.StartSeconds := 0;
  Worker.Output := TChildOutput.Callback;
  Worker.OnLine := Lines;
  S.Add(Worker);

  var Flaky := TSupervisedChild.Create('flaky', Puy('WriteLn(''starting and failing''); Halt(1)'));
  Flaky.Restart := TRestartPolicy.Always;
  Flaky.StartSeconds := 0;
  Flaky.Output := TChildOutput.Callback;
  Flaky.OnLine := Lines;
  S.Add(Flaky);

  // Run returns once every child has exited for good; a child given up makes it raise.
  try
    S.Run;
  except
    on E: ESupervisorError do
      WriteLn('supervisor: ', E.Message);
  end;
  for var Info in S.Status do
    WriteLn(Info.Name, ': restarts ', Info.Restarts, ', last ', Info.LastExit.ToString);
end;

begin
  // Under a host without processes (WASI, a sandbox), there is nothing to start.
  PuyPath := GetExecutablePath;
  if (PuyPath = '') or not TCapabilities.Process then
  begin
    WriteLn('child processes are not available here');
    Exit;
  end;
  WriteLn('running as ', GetUserName, ' on ', GetHostName);
  OutputAndStatus;
  PipeAndStop;
  Supervise;
end.
