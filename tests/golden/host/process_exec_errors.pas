// puy-test: native-only, test-child
program ProcessExecErrors;

// Exec refuses the settings that only a child can have, before it looks for the program.
uses
  System.SysUtils, Puy.Net.Sockets, Puy.Process;

procedure Fails(const Command: TCommand);
begin
  try
    Command.Exec;
    WriteLn('nothing');
  except
    on E: Exception do
      WriteLn(E.ClassName, ': ', E.Message);
  end;
end;

function Foo: TCommand;
begin
  Result := TCommand.Create('foo');
end;

begin
  Fails(Foo.Input('text'));
  Fails(Foo.NewProcessGroup);
  Fails(Foo.KillOnParentExit);
  var Listener := TTcpListener.Listen(TIPEndPoint.Parse('127.0.0.1:0'));
  Fails(Foo.PassListener(Listener));
  Listener.Close;
  Fails(Foo.NewNamespaces([TNamespace.Uts]));
  var Child := TCommand.Create(GetEnvironmentVariable('PUY_TEST_CHILD')).Arg('sleep=60000').Spawn;
  Fails(Foo.EnterNamespaces(TProcesses.Open(Child.Pid), [TNamespace.Uts]));
  Child.Kill;
  Child.Wait;
  Fails(Foo.UserMap([TIdRange.Create(0, 1)]));
  Fails(Foo.GroupMap([TIdRange.Create(0, 1)]));
  Fails(Foo.Cgroup('/sys/fs/cgroup/x'));
  Fails(Foo.Stdin(TStdio.Pipe));
  Fails(Foo.Stdout(TStdio.Pipe));
  Fails(Foo.Stderr(TStdio.ToStdout));
end.
