program LinuxContainer;

// A small container tool for Linux: it unpacks an image, starts a container and goes into it,
// without a command of the host such as `unshare`, `mount` or `nsenter`.
//
//   puy run linux_container.pas                  an image made on the spot, and a few commands in it
//   puy run linux_container.pas rootfs.tar.gz    an image of yours (Alpine's minirootfs, say), and
//                                                its shell
//
// It needs root, or a system that lets other users make user namespaces. Elsewhere it says why it
// was skipped.
uses
  Puy.Containers,
  Puy.OS,
  Puy.Paths,
  Puy.Process,
  Puy.Signals,
  Puy.Tar,
  Puy.Tasks,
  Puy.Workers,
  System.Classes,
  System.IOUtils,
  System.SysUtils,
  System.ZLib;

const
  ContainerPath = '/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin';
  // What the container runs. Process 1 of a container ignores a signal that it has no handler for,
  // so it asks for SIGTERM. The first line tells the tool that the container is ready.
  Server = 'trap "exit 0" TERM; echo ready; while :; do sleep 60 & wait $! || exit 1; done';

  // 755, whatever the umask is: the user of the container is another one
  ForEveryone = [
    TFilePermission.fpOwnerRead,
    TFilePermission.fpOwnerWrite,
    TFilePermission.fpOwnerExecute,
    TFilePermission.fpGroupRead,
    TFilePermission.fpGroupExecute,
    TFilePermission.fpOtherRead,
    TFilePermission.fpOtherExecute
  ];

{ The image }

// Packs one layer: a directory for each of Dirs, and the file etc/motd.
procedure MakeLayer(const FileName: string; const Dirs: array of string; const Motd: string);
begin
  var Target := TFile.Create(FileName);
  try
    var Gzip := TZCompressionStream.Create(Target, TZCompressionLevel.zcDefault, 31);
    var Archive := TTarWriter.Create(Gzip);
    for var Dir in Dirs do
    begin
      var Entry := Default(TTarEntry);
      Entry.Kind := TTarEntryKind.Directory;
      Entry.Name := Dir;
      Entry.Permissions := ForEveryone;
      Archive.AddEntry(Entry);
    end;
    Archive.Add(TEncoding.UTF8.GetBytes(Motd + #10), 'etc/motd');
    Archive.Close;
    Gzip.Close;
  finally
    Target.Close;
  end;
end;

procedure UnpackLayer(const FileName, Directory: string);
begin
  var Source := TFile.OpenRead(FileName);
  try
    var Archive := TTarReader.Create(TZDecompressionStream.Create(Source, 31));
    // An image that is not trusted could fill the disk
    Archive.MaxTotalSize := Int64(4) * 1024 * 1024 * 1024;
    Archive.MaxEntryCount := 1000000;
    TDirectory.CreateDirectory(Directory);
    Archive.ExtractAll(
      Directory,
      [],
      function(var Entry: TTarEntry): Boolean
      begin
        // The container gets a /dev of its own
        Result := not (Entry.Kind in
            [
              TTarEntryKind.CharDevice,
              TTarEntryKind.BlockDevice,
              TTarEntryKind.Fifo
            ]);
      end
    );
  finally
    Source.Close;
  end;
end;

{ Inside: the role `init`, which becomes process 1 of the container }

// Root of a user namespace may not make devices, so those of the host are shown.
procedure MountDevices(const Image: TDirectoryScope);
begin
  Image.CreateDirectory('dev');
  TMounts.Mount(
    'tmpfs',
    'dev',
    Image,
    'dev',
    ['mode=755'],
    [TMountFlag.NoSuid, TMountFlag.NoExec]
  );
  for var Name in ['null', 'zero', 'full', 'random', 'urandom', 'tty'] do
  begin
    Image.WriteAllText('dev/' + Name, '');
    TMounts.Bind('/dev/' + Name, Image, 'dev/' + Name);
  end;
  Image.CreateSymLink('dev/fd', '/proc/self/fd');
  Image.CreateSymLink('dev/stdin', '/proc/self/fd/0');
  Image.CreateSymLink('dev/stdout', '/proc/self/fd/1');
  Image.CreateSymLink('dev/stderr', '/proc/self/fd/2');
end;

// What the commands of the container may do: nothing that needs a privilege.
function Confined(const Command: TCommand; Rootless: Boolean): TCommand;
begin
  Result := Command.EnvClear.Env('PATH', ContainerPath)
      .Env('HOME', '/tmp')
      .Capabilities([])
      .NoNewPrivileges;
  // The user namespace has one user, who is the user outside. With root, another one is needed.
  if not Rootless then
    Result.UserId(1000, 1000);
end;

procedure RunInit(const Work: string; Rootless, HostPrograms: Boolean);
begin
  TContainer.SetHostName('box');

  // The layers stay as they are. The changes go to memory and end with the container.
  var Changes := Work + '/changes';
  TMounts.Mount('tmpfs', 'changes', Changes, ['mode=755']);
  // The root of the container has the permissions of this directory
  TDirectory.CreateNew(Changes + '/upper', ForEveryone);
  TDirectory.CreateDirectory(Changes + '/work');
  var Layers := TMounts.OverlayPath(Work + '/layer1');
  if TDirectory.Exists(Work + '/layer2') then
    Layers := TMounts.OverlayPath(Work + '/layer2') + ':' + Layers;
  var Options: TArray<string> := [
    'lowerdir=' + Layers,
    'upperdir=' + TMounts.OverlayPath(Changes + '/upper'),
    'workdir=' + TMounts.OverlayPath(Changes + '/work')
  ];
  // Without privileges, the marks of overlay have to be attributes that a user may write
  if Rootless then
    Options := Options + ['userxattr'];
  var Root := Work + '/root';
  TMounts.Mount('overlay', 'box', Root, Options, [TMountFlag.NoDev]);
  // Held open: a symbolic link in the image cannot lead what follows out of it
  var Image := TDirectoryScope.Create(Root, TScopeLinks.NoLinks);

  // The image made on the spot has no programs: those of the host are shown, read-only
  if HostPrograms then
    for var Name in ['usr', 'bin', 'lib', 'lib64'] do
      if TDirectory.Exists('/' + Name) then
      begin
        Image.CreateDirectory(Name);
        TMounts.Bind(
          '/' + Name,
          Image,
          Name,
          [TMountFlag.ReadOnly, TMountFlag.NoSuid, TMountFlag.NoDev]
        );
      end;

  // Before the switch: in a user namespace the kernel allows /proc only while another is in sight
  Image.CreateDirectory('proc');
  TMounts.Mount(
    'proc',
    'proc',
    Image,
    'proc',
    [],
    [TMountFlag.NoSuid, TMountFlag.NoDev, TMountFlag.NoExec]
  );
  MountDevices(Image);
  Image.CreateDirectory('tmp');
  TMounts.Mount(
    'tmpfs',
    'tmp',
    Image,
    'tmp',
    ['mode=1777'],
    [TMountFlag.NoSuid, TMountFlag.NoDev]
  );
  Image.Close;

  TContainer.SwitchRoot(Root);
  // The shell takes the place of this program, and is process 1 from here on
  Confined(TCommand.Create('/bin/sh').Args(['-c', Server]), Rootless).Exec;
end;

// The role `check`.
procedure RunCheck;
begin
  try
    TMounts.Mount('proc', 'proc', '/proc', []);
  except
    on E: EInOutError do
      Write(E.Message);
  end;
end;

{ Outside }

// The namespaces of the container. Who is not root needs one for the users too, to be root there.
function Namespaces(Rootless: Boolean): TNamespaces;
begin
  Result := [
    TNamespace.Mount,
    TNamespace.Pid,
    TNamespace.Uts,
    TNamespace.Ipc,
    TNamespace.Network
  ];
  if Rootless then
    Include(Result, TNamespace.User);
end;

// Why no container can be started here, or ''. Tries the namespaces, and the mount that a system
// may still refuse in them.
function Obstacle(Rootless: Boolean): string;
begin
  try
    var Check := TCommand.CreateRole('check', []).NewNamespaces(Namespaces(Rootless)).Output(False);
    Result := Check.StdoutText;
  except
    on E: ENotSupportedException do
      Result := E.Message;
    on E: EInOutError do
      Result := E.Message;
  end;
end;

// Runs a shell with Args in the container of Pid, and returns when it ends.
procedure Enter(Pid: Cardinal; Rootless: Boolean; const Args: array of string);
begin
  // Entering changes the namespaces and nothing else: the limits have to be given again
  var Shell := Confined(TCommand.Create('/bin/sh').Args(Args), Rootless);
  Shell.Env('TERM', GetEnvironmentVariable('TERM'));
  Shell.EnterNamespaces(TProcesses.Open(Pid), Namespaces(Rootless)).Status;
end;

procedure Stop(const Container: TChildProcess);
begin
  Container.Terminate;
  try
    TTask.WithTimeout(
      5000,
      procedure
      begin
        Container.Wait;
      end
    );
  except
    on ETimeoutError do
      Container.Kill;
  end;
  WriteLn('The container has stopped: ', Container.Wait.ToString);
end;

procedure RunContainer(const Work, Image: string; Rootless: Boolean);
begin
  for var Name in ['changes', 'root'] do
    TDirectory.CreateDirectory(Work + '/' + Name);
  if Image <> '' then
    UnpackLayer(Image, Work + '/layer1')
  else
  begin
    MakeLayer(Work + '/base.tar.gz', ['etc', 'opt'], 'from the base layer');
    MakeLayer(Work + '/app.tar.gz', ['etc', 'opt', 'opt/app'], 'from the layer of the application');
    UnpackLayer(Work + '/base.tar.gz', Work + '/layer1');
    UnpackLayer(Work + '/app.tar.gz', Work + '/layer2');
  end;

  // This program again, as process 1 of the new namespaces. A group of its own keeps Ctrl+C from it
  var Container := TCommand.CreateRole(
    'init',
    [Work, BoolToStr(Rootless, True), BoolToStr(Image = '', True)]
  )
      .NewNamespaces(Namespaces(Rootless))
      .Stdin(TStdio.Null)
      .Stdout(TStdio.Pipe)
      .NewProcessGroup
      .KillOnParentExit
      .Spawn;
  if TStreamReader.Create(Container.Stdout).ReadLine <> 'ready' then
    raise EInvalidOperation.Create('The container did not start: ' + Container.Wait.ToString);
  WriteLn('The container is running');
  // The commands below write to the same output by themselves
  Flush(Output);

  try
    if Image <> '' then
    begin
      // Ctrl+C is for the shell. A closed terminal ends it, and the rest is cleaned up here
      var Interrupts := TSignals.Watch([TSignal.sigInt, TSignal.sigHup]);
      try
        Enter(Container.Pid, Rootless, []);
      finally
        Interrupts.Close;
      end;
    end
    else
      for var Script in [
        'echo "host name: $(uname -n)"',
        'echo "process 1: $(tr "\0" " " < /proc/1/cmdline | cut -c 1-10)"',
        'echo "message:   $(cat /etc/motd)"',
        'echo "/opt:      $(ls /opt)"',
        'echo note > /tmp/note; echo "/tmp:      $(ls /tmp)"',
        'touch /usr/note 2> /dev/null || echo "/usr:      read-only"'
      ] do
        Enter(Container.Pid, Rootless, ['-c', Script]);
  finally
    Stop(Container);
  end;
end;

begin
  if TAppWorker.Role = 'init' then
  begin
    RunInit(ParamStr(1), StrToBool(ParamStr(2)), StrToBool(ParamStr(3)));
    Exit;
  end;

  if TAppWorker.Role = 'check' then
  begin
    RunCheck;
    Exit;
  end;

  var Rootless := GetCurrentUser.UserId <> 0;
  var Reason := Obstacle(Rootless);
  if Reason <> '' then
  begin
    WriteLn('Skipped: ', Reason);
    Exit;
  end;

  // For this user alone: the image may hold programs that nobody else should run
  var Work := TPath.Combine(TPath.GetTempPath, 'puy-container-' + IntToStr(GetProcessId));
  TDirectory.CreateNew(
    Work,
    [TFilePermission.fpOwnerRead, TFilePermission.fpOwnerWrite, TFilePermission.fpOwnerExecute]
  );
  try
    RunContainer(Work, ParamStr(1), Rootless);
  finally
    TDirectory.Delete(Work, True);
  end;
end.
