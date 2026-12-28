program Main;

// A user without privileges in a user namespace: one ID of each kind, no way to set the groups,
// and this program from a sealed copy, as the user may not make the mount.
uses
  Puy.OS, Puy.Process, Puy.Workers, System.IOUtils, System.SysUtils;

function Sh(const Script: string): TCommand;
begin
  Result := TCommand.Create('/bin/sh').Args(['-c', Script]);
end;

procedure RunUser;
begin
  Write(Sh('id -u; id -g; echo $(cat /proc/self/uid_map); cat /proc/self/setgroups')
    .NewNamespaces([TNamespace.User]).Output.StdoutText);
  Write(Sh('id -u; id -g').NewNamespaces([TNamespace.User])
    .UserMap([TIdRange.Create(7, 1234)]).GroupMap([TIdRange.Create(8, 1235)])
    .UserId(7, 8).Output.StdoutText);
  try
    Sh('true').NewNamespaces([TNamespace.User]).Groups([0]).Status;
  except
    on E: EInOutError do
      WriteLn(E.Message);
  end;
  try
    Sh('true').NewNamespaces([TNamespace.Uts]).Status;
  except
    on E: EInOutError do
      WriteLn(E.Message);
  end;
  WriteLn(TCommand.CreateRole('box', [GetExecutablePath])
    .NewNamespaces([TNamespace.User, TNamespace.Mount, TNamespace.Pid]).Status.ToString);
end;

begin
  if TAppWorker.Role = 'user' then
    RunUser
  else if TAppWorker.Role = 'box' then
  begin
    Sh('mount -t proc proc /proc').Output;
    WriteLn('same path: ', GetExecutablePath = ParamStr(1));
    WriteLn('name: ', TProcesses.Open(1).Name = TPath.GetFileName(ParamStr(1)));
    Write(Sh('readlink /proc/1/exe | cut -c1-10').Output.StdoutText);
    Halt(3);
  end
  else
    TCommand.CreateRole('user', []).UserId(1234, 1235).Env('PUY_HOME', '/tmp/puy-none').Status;
end.
