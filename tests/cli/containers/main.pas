program Main;

// The mounts, the switch of the root, the host name and the devices of a container, made inside
// new namespaces (docs/spec/stdlib/Puy.Containers/README.md).
uses
  Puy.Containers, Puy.OS, Puy.Process, Puy.Workers, System.IOUtils, System.SysUtils;

var
  // Left out of the messages
  Work: string;

procedure Fails(const Run: TProc);
begin
  try
    Run();
    WriteLn('nothing failed');
  except
    on E: Exception do
      WriteLn(E.ClassName, ': ', E.Message.Replace(Work, '<work>'));
  end;
end;

function Sh(const Script: string): string;
begin
  Result := Trim(TCommand.Create('/bin/sh').Args(['-c', Script]).Output(False).StdoutText);
end;

procedure ShowMounts(const Root: string);
begin
  for var Mount in TMounts.List do
    if Mount.Target.StartsWith(Root) then
      WriteLn(Mount.Target.Substring(Length(Root)), ' ', Mount.Kind, ' ', Mount.Source, ' ',
        Mount.Options[0], ' ', Mount.IsExact);
end;

function OptionsOf(const Target: string): string;
begin
  Result := '';
  for var Mount in TMounts.List do
    if Mount.Target = Target then
      Result := string.Join(',', Mount.Options);
end;

procedure TestBind;
begin
  var Source := Work + '/source';
  ForceDirectories(Source + '/below');
  ForceDirectories(Work + '/a b');
  TMounts.Mount('tmpfs', 'top', Source, ['mode=755'], [TMountFlag.NoSuid]);
  ForceDirectories(Source + '/below');
  TMounts.Mount('tmpfs', 'below', Source + '/below', []);

  // Every mount below gets the flags, and the source keeps its own
  TMounts.Bind(Source, Work + '/a b', [TMountFlag.ReadOnly, TMountFlag.NoExec]);
  ShowMounts(Work);
  WriteLn(OptionsOf(Work + '/a b').StartsWith('ro,nosuid,noexec,relatime'));
  Fails(procedure begin TFile.WriteAllText(Work + '/a b/below/x', ''); end);
  TFile.WriteAllText(Source + '/below/x', '');
  TMounts.Unmount(Work + '/a b', True);

  // Without the mounts below; the flags of the source stay
  TMounts.Bind(Source, Work + '/a b', [TMountFlag.NoDev], False);
  WriteLn(OptionsOf(Work + '/a b').StartsWith('rw,nosuid,nodev,relatime'), ' ',
    TFile.Exists(Work + '/a b/below/x'));
  TMounts.Unmount(Work + '/a b');

  // On the working directory, which goes on naming what the mount hides
  var Before := GetCurrentDir;
  SetCurrentDir(Work + '/a b');
  TMounts.Bind(Source, '.', [TMountFlag.ReadOnly], False);
  SetCurrentDir(Before);
  WriteLn('on the directory: ', OptionsOf(Work + '/a b').StartsWith('ro,'));
  TMounts.Unmount(Work + '/a b');

  // A single file, and no flags
  TFile.WriteAllText(Source + '/file', 'text');
  TFile.WriteAllText(Work + '/file', '');
  TMounts.Bind(Source + '/file', Work + '/file');
  for var Mount in TMounts.List do
    if Mount.Target = Work + '/file' then
      WriteLn(TFile.ReadAllText(Work + '/file'), ' ', Mount.Root);

  // A failure leaves no mount
  Fails(procedure begin TMounts.Bind(Source, '/none', [TMountFlag.ReadOnly]); end);
  Fails(procedure begin TMounts.Bind('/none', '/tmp', [], False); end);
  Fails(procedure begin TMounts.Mount('tmpfs', 'none', '/none', []); end);
  Fails(procedure begin TMounts.Unmount('/none'); end);
  Fails(procedure begin TMounts.MakePrivate('/none'); end);
  Fails(procedure begin TMounts.Unmount(Work + '/a b'); end);
  Fails(procedure begin TMounts.MakePrivate(Work + '/a b'); end);
  TMounts.MakePrivate;
end;

// The last step of the container, in its new root.
procedure RunInside;
begin
  TestBind;

  TContainer.SetHostName('box');
  WriteLn('host: ', GetHostName);

  // Names of layers that overlay would read as more than one
  var Lower1 := Work + '/sha256:1,a';
  var Lower2 := Work + '/sha256:2\b';
  for var Dir in [Lower1, Lower2, Work + '/upper:,', Work + '/merged'] do
    ForceDirectories(Dir);
  for var Dir in ['/bin', '/dev', '/proc', '/lower1'] do
    ForceDirectories(Lower1 + Dir);
  ForceDirectories(Lower2 + '/lower2');
  // Overlay does not take its upper layer from every file system
  TMounts.Mount('tmpfs', 'layers', Work + '/upper:,', []);
  ForceDirectories(Work + '/upper:,/up');
  ForceDirectories(Work + '/upper:,/work');
  var Lowest := 'lowerdir=' + TMounts.OverlayPath(Lower2) + ':' + TMounts.OverlayPath(Lower1);
  TMounts.Mount('overlay', 'box', Work + '/merged', [
    Lowest,
    'upperdir=' + TMounts.OverlayPath(Work + '/upper:,/up'),
    'workdir=' + TMounts.OverlayPath(Work + '/upper:,/work')]);
  WriteLn('option as given: ', OptionsOf(Work + '/merged').Contains(Lowest));
  TFile.WriteAllText(Work + '/merged/written', '');
  WriteLn('upper: ', TFile.Exists(Work + '/upper:,/up/written'));

  // A failed switch changes nothing
  var Before := GetCurrentDir;
  Fails(procedure begin TContainer.SwitchRoot(Work + '/sha256:1,a'); end);
  Fails(procedure begin TContainer.SwitchRoot('/none'); end);
  WriteLn('same directory: ', GetCurrentDir = Before);

  // A static program for the new root is hard to come by: the libraries of the host come along
  var Host := Work + '/merged';
  for var Dir in ['/bin', '/lib', '/lib64', '/usr'] do
    if TDirectory.Exists(Dir) then
    begin
      ForceDirectories(Host + Dir);
      TMounts.Bind(Dir, Host + Dir, [TMountFlag.ReadOnly]);
    end;
  // In a user namespace the kernel allows this only while another /proc is in sight
  TMounts.Mount('proc', 'proc', Host + '/proc', []);
  TContainer.SwitchRoot(Host);
  WriteLn('directory: ', GetCurrentDir);
  var Entries := '';
  for var Entry in TDirectory.GetFileSystemEntries('/') do
    if Entry.StartsWith('/lower') or Entry.StartsWith('/written') then
      Entries := Entries + Entry + ' ';
  WriteLn('root: ', Entries);
  WriteLn('old root: ', TDirectory.Exists(Work));
  var Count := 0;
  for var Mount in TMounts.List do
    if Mount.Target = '/' then
      Inc(Count);
  WriteLn('mounts on /: ', Count);
  TMounts.Mount('tmpfs', 'dev', '/dev', ['mode=755'], [TMountFlag.NoSuid]);
  try
    TCommand.CreateSelf.Status;
  except
    on E: EInOutError do
      WriteLn('no own program: ', E.ErrorKind);
  end;
  TMounts.Unmount('/proc');
  try
    TMounts.List;
  except
    on E: EInOutError do
      WriteLn('no /proc: ', E.ErrorKind);
  end;
  TCommand.Create('/bin/sh').Args(['-c', 'echo "process $$ on $(uname -n)"; exit 5'])
    .Capabilities([]).NoNewPrivileges.Exec;
end;

begin
  Work := ParamStr(1);
  if TAppWorker.Role = 'inside' then
  begin
    RunInside;
    Exit;
  end;
  if TAppWorker.Role = 'sharing' then
  begin
    // A mount namespace of another tool, with a mount below its private `/` that is shared
    var Shared := Work + '/shared';
    ForceDirectories(Shared);
    ForceDirectories(Work + '/new');
    TMounts.Mount('tmpfs', 'shared', Shared, []);
    Sh('mount --make-shared ' + Shared);
    ForceDirectories(Shared + '/below');
    TMounts.Mount('tmpfs', 'below', Shared + '/below', []);
    TMounts.Mount('tmpfs', 'new', Work + '/new', []);
    TFile.WriteAllText(Work + '/switch.pas',
      'uses Puy.Containers; begin TContainer.SwitchRoot(''' + Work + '/new''); WriteLn(''switched''); end');
    WriteLn(Sh('unshare -m --propagation unchanged "' + GetExecutablePath + '" run ' + Work +
      '/switch.pas 2>&1'));
    WriteLn('kept: ', OptionsOf(Shared + '/below') <> '');
    Exit;
  end;
  if TAppWorker.Role = 'outside' then
  begin
    // The namespace of the mounts was forgotten
    Fails(procedure begin TContainer.SwitchRoot(Work); end);
    // The one that takes the place of a part has the same program outside
    if ParamCount = 1 then
      TCommand.CreateRole('outside', [Work, 'again']).Exec;
    Exit;
  end;

  var Name := GetHostName;
  Work := GetCurrentDir + '/work';
  ForceDirectories(Work);
  WriteLn(TCommand.CreateRole('inside', [Work])
    .NewNamespaces([TNamespace.Mount, TNamespace.Pid, TNamespace.Uts, TNamespace.Ipc])
    .Status.ToString);
  WriteLn('host name kept: ', GetHostName = Name);
  Write('left mounts: ');
  ShowMounts(Work);
  WriteLn;
  TCommand.CreateRole('sharing', [Work]).NewNamespaces([TNamespace.Mount]).Status;
  TCommand.CreateRole('outside', [Work]).NewNamespaces([TNamespace.Pid]).Status;
end.
