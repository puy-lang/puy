program Main;

// What only Linux has is refused at the start of the child on the other systems.
uses
  Puy.OS, Puy.Process, System.SysUtils;

procedure Try_(const What: string; const Command: TCommand);
begin
  try
    Command.Status;
    WriteLn(What, ': started');
  except
    on E: ENotSupportedException do
      WriteLn(What, ': ', E.Message);
  end;
end;

function Foo: TCommand;
begin
  Result := TCommand.Create('/bin/foo');
end;

begin
  Try_('new', Foo.NewNamespaces([TNamespace.Mount]));
  Try_('enter', Foo.EnterNamespaces(TProcesses.Open(GetProcessId), [TNamespace.Pid]));
  Try_('cgroup', Foo.Cgroup('/sys/fs/cgroup/x'));
  Try_('groups', Foo.Groups([]));
  Try_('capabilities', Foo.Capabilities([]));
  Try_('privileges', Foo.NoNewPrivileges);
end.
