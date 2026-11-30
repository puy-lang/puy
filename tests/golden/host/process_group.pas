// puy-test: native-only, test-child
program ProcessGroup;

// Ending a new group closes the output inherited by its descendant.
uses
  System.Classes, System.SysUtils, Puy.Process, Puy.Tasks;

procedure CheckNoGroup(const Send: TProc);
begin
  try
    Send;
    WriteLn(False);
  except
    on E: EInvalidOperation do WriteLn(E.ClassName, ': ', E.Message);
  end;
end;

procedure CheckGroup(const Command: TCommand; Force: Boolean);
begin
  var Child := Command.Spawn;
  var Reader := TStreamReader.Create(Child.Stdout);
  try
    TTask.WithTimeout(10000,
      procedure
      begin
        if Reader.ReadLine <> 'ready' then
          raise Exception.Create('child did not become ready');
        if Force then
          Child.KillGroup
        else
          Child.TerminateGroup;
        WriteLn(Reader.ReadToEnd = '');
      end);
  except
    on E: ETimeoutError do
    begin
      Child.KillGroup;
      WriteLn(False);
    end;
  end;
  var Status := Child.Wait;
  if Force then
  begin
    WriteLn(Status.Success);
    Child.TerminateGroup;
    Child.KillGroup;
  end;
end;

begin
  var ProgramName := GetEnvironmentVariable('PUY_TEST_CHILD');
  var Child := TCommand.Create(ProgramName).Arg('sleep=60000')
    .NewProcessGroup.NewProcessGroup(False).Spawn;
  CheckNoGroup(procedure begin Child.TerminateGroup; end);
  CheckNoGroup(procedure begin Child.KillGroup; end);
  Child.Kill;
  Child.Wait;

  // Let the descendant signal readiness. On Windows it may still be joining the console
  // just after the parent spawns it and could miss an early Ctrl+Break.
  var Command := TCommand.Create(ProgramName).Args(['spawn=ready_sleep=60000', 'sleep=60000'])
    .NewProcessGroup.Stdout(TStdio.Pipe);
  CheckGroup(Command, True);
  CheckGroup(Command, False);
end.
