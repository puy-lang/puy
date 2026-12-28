program Main;

// TCommand.Cgroup: the child is in the cgroup from its first instruction. The hierarchy is mounted
// in a mount namespace of its own, so that the case does not depend on where the system has it.
uses
  Puy.Process, Puy.Workers, System.SysUtils;

function Sh(const Script: string): TCommand;
begin
  Result := TCommand.Create('/bin/sh').Args(['-c', Script]);
end;

begin
  if TAppWorker.Role = '' then
  begin
    ForceDirectories('hierarchy');
    TCommand.CreateRole('inside', []).NewNamespaces([TNamespace.Mount]).Status;
    Exit;
  end;
  Sh('mount -t cgroup2 none hierarchy && mkdir hierarchy/puy-test-$PPID').Output;
  var Group := GetCurrentDir + '/hierarchy/puy-test-' + Trim(Sh('echo $PPID').Output.StdoutText);
  try
    Write(Sh('grep ^0:: /proc/self/cgroup | grep -o "puy-test-" ').Cgroup(Group).Output.StdoutText);
    Write(Sh('cat /proc/self/cgroup | grep ^0::')
      .Cgroup(Group).NewNamespaces([TNamespace.Cgroup]).Output.StdoutText);
    Sh('echo 1 > ' + Group + '/cgroup.freeze').Output;
    try
      Sh('true').Cgroup(Group).Status;
    except
      on E: EInvalidOperation do
        WriteLn(E.Message.Replace(Group, '<group>'));
    end;
  finally
    Sh('rmdir ' + Group).Output;
  end;
end.
