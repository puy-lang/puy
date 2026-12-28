program Main;

// New namespaces, entering those of a running process, and what does not leak out of them
// (docs/spec/stdlib/Puy.Process/README.md 2.6).
uses
  Puy.Net.Sockets, Puy.OS, Puy.Process, Puy.Workers, System.IOUtils, System.SysUtils;

const
  All = [TNamespace.Mount, TNamespace.Pid, TNamespace.Uts, TNamespace.Ipc, TNamespace.Network,
    TNamespace.Cgroup];

function Sh(const Script: string): TCommand;
begin
  Result := TCommand.Create('/bin/sh').Args(['-c', Script]);
end;

procedure Report(const Title: string; const Command: TCommand);
begin
  Write(Title, ': ', Command.Output.StdoutText);
end;

procedure Fails(const Command: TCommand);
begin
  try
    WriteLn(Command.Status.ToString);
  except
    on E: EInOutError do
      WriteLn(E.Message);
  end;
end;

// A script that tells whether the file the process Pid runs is out of reach: a copy in memory, or
// on a read-only mount. A write would be refused anyway while the program runs, so this changes
// the times, which only such a mount refuses. Not the mode: some versions of chmod do nothing when
// it stays the same.
function Guarded(const Pid: string): string;
begin
  Result := 'case "$(readlink /proc/' + Pid + '/exe)" in /memfd:*) echo guarded;; ' +
      '*) touch -c /proc/' + Pid + '/exe 2>&1 | grep -q "Read-only file system" && echo guarded;; esac';
end;

// Process 1 of the namespaces, which stays until the parent stops its group.
procedure RunInside(const Dir: string);
begin
  WriteLn('inside: arg ', Dir <> '', ', variable "', GetEnvironmentVariable('PUY_EXECUTABLE'), '"');
  WriteLn('same path: ', GetExecutablePath = ParamStr(2));
  try
    // The maps would go to another process with the ID that the child has in here
    Sh('true').NewNamespaces([TNamespace.User]).Status;
  except
    on E: EInvalidOperation do
      WriteLn(E.Message);
  end;
  Sh('mount -t proc proc /proc && mount -t tmpfs none ' + Dir + ' && echo box > ' + Dir + '/name')
    .Output;
  Report('process', Sh('echo $PPID'));
  var Listener := TTcpListener.Listen(TIPEndPoint.Create(TIPAddress.Loopback, 0));
  TTcpClient.Connect(Listener.LocalEndPoint).Close;
  WriteLn('loopback: up');
  WriteLn('name: ', TProcesses.Open(1).Name = TPath.GetFileName(ParamStr(2)));
  Report('own program', Sh(Guarded('1')));
  // A script that has the kernel run the program that starts it, from inside
  TFile.WriteAllText(
    Dir + '/evil',
    '#!/proc/self/exe run'#10 +
        'uses Puy.Process;'#10 +
        'begin'#10 +
        '  TCommand.Create(''/bin/sh'').Args([''-c'', ''' + Guarded('$PPID') + ''']).Status;'#10 +
        'end'#10
  );
  Sh('chmod +x ' + Dir + '/evil && touch ' + Dir + '/ready').Output;
  // The parent sees `ready` through the root of this process
  Sleep(60000);
end;

// Dies without the time to clean up, with a child in new namespaces.
procedure RunMiddle;
begin
  var Child := Sh('sleep 60').NewNamespaces([TNamespace.Pid]).KillOnParentExit
    .Stdout(TStdio.Null).Spawn;
  WriteLn(Child.Pid);
  Flush(Output);
  TProcesses.Open(GetProcessId).Kill;
  Sleep(60000);
end;

begin
  if TAppWorker.Role = 'inside' then
  begin
    RunInside(ParamStr(1));
    Exit;
  end;
  if TAppWorker.Role = 'entering' then
  begin
    var Other := Sh('sleep 60').NewNamespaces([TNamespace.Mount]).KillOnParentExit.Spawn;
    Report('again', Sh('echo once').EnterNamespaces(TProcesses.Open(Other.Pid), [TNamespace.Mount]));
    Exit;
  end;
  if TAppWorker.Role = 'middle' then
  begin
    RunMiddle;
    Exit;
  end;

  // Every status is the child's own
  WriteLn(Sh('[ $$ = 1 ] && exit 7').NewNamespaces([TNamespace.Pid]).Status.ToString);
  WriteLn(Sh('kill -9 $$; exit 1').NewNamespaces([TNamespace.Uts]).Status.ToString);

  var Dir := GetCurrentDir + '/mounted';
  ForceDirectories(Dir);
  var Box := TCommand.CreateRole('inside', [Dir, GetExecutablePath])
    .Env('PUY_EXECUTABLE', '/fake').NewNamespaces(All)
    .NewProcessGroup.KillOnParentExit.Spawn;
  var Process := TProcesses.Open(Box.Pid);
  var Seen := '/proc/' + IntToStr(Box.Pid) + '/root' + Dir;
  for var I := 1 to 600 do
  begin
    if TFile.Exists(Seen + '/ready') then
      Break;
    Sleep(50);
  end;
  WriteLn('mounted out here: ', TFile.Exists(Dir + '/name'));

  Report('entered', Sh('cat name; pwd | grep -o "[^/]*$"; hostname > /dev/null 2>&1; echo $(($$ > 1 && $$ < 200))')
    .EnterNamespaces(Process, [TNamespace.Mount, TNamespace.Pid]).Dir(Dir));
  Report('root', Sh('pwd').EnterNamespaces(Process, [TNamespace.Mount]));
  Report('network', Sh('cat /proc/self/net/dev | grep -c :').EnterNamespaces(Process, [TNamespace.Network]));
  Report('entered and new', Sh('echo $$')
    .EnterNamespaces(Process, [TNamespace.Uts]).NewNamespaces([TNamespace.Pid]));
  Report('script', TCommand.Create(Dir + '/evil').Env('PUY_HOME', '/tmp/puy-none')
    .EnterNamespaces(Process, [TNamespace.Mount, TNamespace.Pid]));
  Fails(TCommand.Create('/none/program').EnterNamespaces(Process, [TNamespace.Mount]));
  Fails(Sh('true').Dir('/none').EnterNamespaces(Process, [TNamespace.Mount]));

  Box.KillGroup;
  WriteLn(Box.Wait.ToString);
  try
    Sh('true').EnterNamespaces(Process, [TNamespace.Uts]).Status;
  except
    on E: EInOutError do
      WriteLn(E.Message.Replace(IntToStr(Box.Pid), '<pid>'));
  end;

  // What a program was given by mistake does not keep it from starting itself for the mounts
  WriteLn(TCommand.CreateRole('entering', []).Env('PUY_START', 'x').Status.ToString);

  // A user namespace with ranges, which only root may write
  Report('users', Sh('id -u; id -g; echo $(cat /proc/self/uid_map); echo $(cat /proc/self/gid_map)')
    .NewNamespaces([TNamespace.User])
    .UserMap([TIdRange.Create(0, 1000, 10), TIdRange.Create(10, 2000, 5)])
    .GroupMap([TIdRange.Create(0, 1000, 10)]));
  Report('user 3', Sh('id -u; id -g; id -G').NewNamespaces([TNamespace.User])
    .UserMap([TIdRange.Create(0, 1000, 10)]).GroupMap([TIdRange.Create(0, 1000, 10)])
    .UserId(3, 4).Groups([5]));
  Fails(Sh('true').NewNamespaces([TNamespace.User])
    .UserMap([TIdRange.Create(0, 1000, 10), TIdRange.Create(5, 2000, 5)]));

  // The end of the parent reaches a child whose parent is out of its sight
  var Orphan := StrToInt64(Trim(TCommand.CreateRole('middle', []).Output(False).StdoutText));
  var Left: TProcess;
  for var I := 1 to 200 do
  begin
    if not TProcesses.TryOpen(Orphan, Left) then
      Break;
    Sleep(50);
  end;
  WriteLn('left behind: ', TProcesses.TryOpen(Orphan, Left));
end.
