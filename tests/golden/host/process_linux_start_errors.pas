// puy-test: native-only, test-child
program ProcessLinuxStartErrors;

// What cannot be meant is refused on every system: at the call where it takes no other setting,
// else at the start, before anything is started.
uses
  System.SysUtils, Puy.Process;

procedure Fails(const Run: TProc);
begin
  try
    Run;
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
  Fails(procedure begin TCommand.CreateRole('', []); end);
  Fails(procedure begin TCommand.CreateRole(StringOfChar('r', 65), []); end);
  Fails(procedure begin Foo.EnterNamespaces(nil, [TNamespace.Pid]); end);
  Fails(procedure begin Foo.UserMap([]); end);
  Fails(procedure begin Foo.GroupMap([TIdRange.Create(0, 1), TIdRange.Create(1, 5, 0)]); end);
  Fails(procedure begin Foo.Cgroup(''); end);
  Fails(procedure begin Foo.Cgroup('a'#0); end);
  var Child := TCommand.Create(GetEnvironmentVariable('PUY_TEST_CHILD')).Arg('sleep=60000').Spawn;
  var Target := TProcesses.Open(Child.Pid);
  Fails(
    procedure
    begin
      Foo.EnterNamespaces(Target, [TNamespace.Uts, TNamespace.Pid])
        .NewNamespaces([TNamespace.Pid, TNamespace.Ipc]).Spawn;
    end
  );
  Fails(procedure begin Foo.NewNamespaces([TNamespace.Uts]).UserMap([TIdRange.Create(0, 1)]).Spawn; end);
  Fails(procedure begin Foo.GroupMap([TIdRange.Create(0, 1)]).Spawn; end);
  Fails(procedure begin Foo.EnterNamespaces(Target, [TNamespace.Mount]).Spawn; end);
  Fails(
    procedure
    begin
      TCommand.Create('/bin/foo').Dir('a').EnterNamespaces(Target, [TNamespace.Mount]).Spawn;
    end
  );
  // Taken back, nothing of Linux is left
  Fails(
    procedure
    begin
      TCommand.Create('puy-no-such-program').NewNamespaces([TNamespace.Pid]).NewNamespaces([])
        .NoNewPrivileges.NoNewPrivileges(False).Spawn;
    end
  );
  Child.Kill;
  Child.Wait;
  // The output of the first child is taken away and closed all the same
  var First := TCommand.Create(GetEnvironmentVariable('PUY_TEST_CHILD')).Arg('exit=0')
    .Stdout(TStdio.Pipe).Spawn;
  Fails(
    procedure
    begin
      Foo.Stdin(TStdio.FromChild(First)).UserMap([TIdRange.Create(0, 1)]).Spawn;
    end
  );
  WriteLn('taken: ', First.Stdout = nil);
  First.Wait;
end.
