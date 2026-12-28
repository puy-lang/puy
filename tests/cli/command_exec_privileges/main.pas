program Main;

// The program gets the user, the groups and the capabilities. When it cannot start, every thread
// of this one has what it had.
uses
  Puy.OS, Puy.Process, Puy.Workers, System.IOUtils, System.SysUtils;

const
  Fields = 'Uid|Gid|Groups|CapInh|CapPrm|CapEff|CapBnd|CapAmb|NoNewPrivs';

// The privileges of all the threads, each once.
function Threads: string;
begin
  Result := TCommand.Create('/bin/sh')
    .Args(['-c', 'cat /proc/$PPID/task/*/status | grep -E "^(' + Fields + ')" | sort -u']).Output.StdoutText;
end;

function Limited(const Command: TCommand): TCommand;
begin
  Result := Command.UserId(1234, 1235).Groups([7, 8])
    .Capabilities([TLinuxCapability.NetBindService]).NoNewPrivileges;
end;

begin
  if TAppWorker.Role = 'limited' then
    Limited(TCommand.Create('/bin/grep').Args(['-E', '^(' + Fields + ')', '/proc/self/status'])).Exec
  else if TAppWorker.Role = 'user' then
    TCommand.Create('/bin/grep').Args(['-E', '^(Uid|Gid|Groups):', '/proc/self/status']).UserId(1234, 1235).Exec
  else if TAppWorker.Role = 'refused' then
    try
      TCommand.Create('/bin/true').Groups([1]).Exec;
    except
      on E: EInOutError do
        WriteLn(E.ErrorKind, ': ', E.Message);
    end
  else
  begin
    Write(TCommand.CreateRole('limited', []).Output.StdoutText);
    Write(TCommand.CreateRole('user', []).Output.StdoutText);
    // In a directory that lets anybody in
    var Broken := '/tmp/puy-exec-' + IntToStr(GetProcessId);
    TFile.WriteAllText(Broken, '#!/nowhere/sh'#10);
    TCommand.Create('/bin/chmod').Args(['755', Broken]).Output;
    var Before := Threads;
    try
      // The interpreter that is not there fails last.
      Limited(TCommand.Create(Broken)).Dir('/').Exec;
    except
      on E: EInOutError do
        WriteLn(StringReplace(E.Message, Broken, 'broken', []));
    end;
    // The thread that tried may take a moment to be gone
    for var I := 1 to 100 do
      if Threads <> Before then
        Sleep(10);
    WriteLn('changed: ', Threads <> Before);
    // The failure of a step names it
    TFile.Delete(Broken);
    Write(TCommand.CreateRole('refused', []).Capabilities([TLinuxCapability.DacOverride]).Output.StdoutText);
  end;
end.
