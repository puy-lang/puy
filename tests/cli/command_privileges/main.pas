program Main;

// Groups, Capabilities and NoNewPrivileges, as the child sees them in /proc.
uses
  Puy.Process, System.SysUtils;

procedure Show(const Title: string; const Command: TCommand);
begin
  WriteLn(Title);
  Write(Command.Output.StdoutText);
end;

function Status(const Fields: string): TCommand;
begin
  Result := TCommand.Create('/bin/sh')
    .Args(['-c', 'id -u; id -g; echo "groups" $(id -G); grep -E "^(' + Fields + ')" /proc/self/status']);
end;

const
  Sets = 'CapInh|CapPrm|CapEff|CapBnd|CapAmb|NoNewPrivs';

begin
  Show('user with one', Status(Sets).UserId(1234, 1235).Groups([7, 8])
    .Capabilities([TLinuxCapability.NetBindService]).NoNewPrivileges);
  Show('user with none', Status(Sets).UserId(1234, 1235).Capabilities([]));
  Show('root with two', Status(Sets).Groups([9])
    .Capabilities([TLinuxCapability.Chown, TLinuxCapability.Setgid]));
  Show('taken back', Status('NoNewPrivs').NoNewPrivileges.NoNewPrivileges(False).Groups([]));
  try
    // The cgroup comes before the rest, and its step is named
    TCommand.Create('/bin/true').Capabilities([]).Cgroup('/nowhere').Status;
  except
    on E: EInOutError do
      WriteLn(E.ErrorKind = TIOErrorKind.ekNotFound, ' ', E.ErrorCode, ' ', E.Message);
  end;
end.
