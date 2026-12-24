program ProcessSignals;

// The signals between the processes of the page (docs/spec/web.md 4.8, 4.12): to a child with and
// without a watcher, by name and number, to a group, and SIGCHLD to the parent.

uses
  Puy.OS,
  Puy.Process,
  Puy.Signals,
  Puy.Tasks,
  System.SysUtils;

procedure RunChild(const What: string);
begin
  if What = 'watch' then
  begin
    var Watcher := TSignals.Watch([TSignal.sigUsr1, TSignal.sigTerm]);
    WriteLn('ready');
    Flush(Output);
    repeat
      var S := Watcher.Receive;
      WriteLn('got ', Ord(S));
      Flush(Output);
      if S = TSignal.sigTerm then
        Halt(5);
    until False;
  end
  else if What = 'spin' then
  begin
    WriteLn('ready');
    Flush(Output);
    var N := 0;
    while True do
      N := (N + 1) mod 1000;
  end
  else if What = 'group' then
  begin
    // Its child is in its group, and holds its output
    TCommand.CreateSelf.Arg('watch').Spawn;
    Sleep(60000);
  end
  else
    try
      WriteLn('ready');
      Flush(Output);
      Sleep(60000);
    finally
      WriteLn('cleaned up');
    end;
end;

function Start(const What: string; Group: Boolean = False): TChildProcess;
begin
  Result := TCommand.CreateSelf.Arg(What).Stdout(TStdio.Pipe).NewProcessGroup(Group).Spawn;
end;

procedure Show(const What: string; const Child: TChildProcess);
begin
  var Said := Child.Communicate;
  WriteLn(What, ': ', Said.StdoutText.Trim.Replace(#10, ', '), '; ', Said.Status.ToString);
end;

procedure WaitReady(const Child: TChildProcess);
begin
  var Buffer: TBytes;
  SetLength(Buffer, 6);
  Child.Stdout.Read(Buffer, 0, 6);
end;

begin
  if ParamCount > 0 then
  begin
    RunChild(ParamStr(1));
    Exit;
  end;
  var Child := Start('sleep');
  WaitReady(Child);
  Child.Terminate;
  Show('SIGTERM', Child);
  Child := Start('sleep');
  WaitReady(Child);
  Child.Kill;
  Show('SIGKILL', Child);
  Child := Start('spin');
  WaitReady(Child);
  Child.Kill;
  Show('SIGKILL while it computes', Child);
  Child := Start('sleep');
  WaitReady(Child);
  Child.SendSignal(TSignal.sigChld);
  Child.SendSignal(TSignal.sigHup);
  Show('SIGHUP', Child);
  // Sent before the program can watch: it ends where it first waits
  Child := Start('watch');
  Child.Terminate;
  Show('SIGTERM at once', Child);
  Child := Start('watch');
  WaitReady(Child);
  Child.SendSignal(TSignal.sigUsr1);
  Child.SendSignal(15);
  Show('watched', Child);
  // Nothing is sent once it ended
  Child.Kill;
  Child.SendSignal(TSignal.sigUsr1);
  Child := Start('sleep');
  var Unsendable: TArray<Integer> := [19, 64];
  for var Number in Unsendable do
    try
      Child.SendSignal(Number);
    except
      on E: Exception do
        WriteLn(Number, ': ', E.ClassName, ': ', E.Message);
    end;
  Child.Kill;
  Child := Start('group', True);
  WaitReady(Child);
  Child.KillGroup;
  Show('group', Child);
  // SIGCHLD comes when the end can be read
  var Watcher := TSignals.Watch([TSignal.sigChld]);
  Child := TCommand.CreateSelf.Arg('sleep').Stdout(TStdio.Null).Spawn;
  Child.Kill;
  Watcher.Receive;
  var Status: TExitStatus;
  WriteLn('SIGCHLD: ', Child.TryWait(Status), ', ', Status.ToString);
end.
