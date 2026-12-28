program Main;

// Mounts in a directory held open: no symbolic link in it, and no program that replaces a
// directory meanwhile, leads them out (docs/spec/stdlib/Puy.Containers/README.md 2.5).
uses
  Puy.Containers, Puy.Paths, Puy.Process, Puy.Testing, Puy.Workers, System.IOUtils, System.SysUtils;

var
  // Left out of the messages
  Work: string;

procedure Fails(const Run: TProc);
begin
  try
    Run();
    WriteLn('nothing failed');
  except
    on E: EInOutError do
      WriteLn(E.ErrorKind, ': ', E.Message.Replace(Work, '<work>'));
    on E: Exception do
      WriteLn(E.ClassName, ': ', E.Message.Replace(Work, '<work>'));
  end;
end;

procedure ShowMounts(const Title: string);
begin
  WriteLn(Title);
  for var Mount in TMounts.List do
    if Mount.Target.StartsWith(Work + '/') then
      WriteLn('  ', Mount.Target.Substring(Length(Work)), ' ', Mount.Source, ' ', Mount.Options[0]);
end;

function CountOf(const Target: string): Integer;
begin
  Result := 0;
  for var Mount in TMounts.List do
    if Mount.Target = Target then
      Inc(Result);
end;

procedure TestLinks(const Root: TDirectoryScope);
begin
  // A link inside is followed, one that leads out is not
  TMounts.Mount('tmpfs', 'one', Root, 'data', ['mode=755']);
  Root.WriteAllText('data/file', 'text');
  Root.CreateDirectory('data/below');
  Root.CreateDirectory('data/sub');
  TMounts.Mount('tmpfs', 'two', Root, 'link/below/../sub', [], [TMountFlag.ReadOnly]);
  ShowMounts('mounted');
  Fails(procedure begin TMounts.Mount('tmpfs', 'x', Root, 'evil', []); end);
  Fails(procedure begin TMounts.Mount('tmpfs', 'x', Root, 'evil/sub', []); end);
  Fails(procedure begin TMounts.Mount('tmpfs', 'x', Root, 'absolute', []); end);
  Fails(procedure begin TMounts.Mount('tmpfs', 'x', Root, '../out', []); end);
  Fails(procedure begin TMounts.Mount('tmpfs', 'x', Root, '/data', []); end);
  Fails(procedure begin TMounts.Mount('tmpfs', 'x', Root, 'none', []); end);
  Fails(procedure begin TMounts.Mount('none', 'x', Root, 'data', []); end);
  Fails(procedure begin TMounts.Bind('/none', Root, 'data'); end);
  Fails(procedure begin TMounts.Bind(Work, Root, 'evil'); end);
  var NoLinks := TDirectoryScope.Create(Root.Path, TScopeLinks.NoLinks);
  Fails(procedure begin TMounts.Mount('tmpfs', 'x', NoLinks, 'link', []); end);
  NoLinks.Close;

  // Neither the link nor what it points to is unmounted
  Fails(procedure begin TMounts.Unmount(Root, 'link'); end);
  Fails(procedure begin TMounts.Unmount(Root, 'evil'); end);
  Fails(procedure begin TMounts.Unmount(Root, 'evil/sub'); end);
  Fails(procedure begin TMounts.Unmount(Root, 'none'); end);
  Fails(procedure begin TMounts.Unmount(Root, 'plain'); end);
  TMounts.Unmount(Root, 'link/sub');
  // An open file keeps the mount in use
  var Stream := Root.OpenRead('data/file');
  Fails(procedure begin TMounts.Unmount(Root, 'data'); end);
  TMounts.Unmount(Root, 'data', True);
  Stream.Close;
  ShowMounts('unmounted');
end;

procedure TestBind(const Root: TDirectoryScope);
begin
  var Source := Work + '/source';
  ForceDirectories(Source);
  TMounts.Mount('tmpfs', 'top', Source, []);
  ForceDirectories(Source + '/below');
  TMounts.Mount('tmpfs', 'below', Source + '/below', []);
  TFile.WriteAllText(Source + '/file', 'text');

  TMounts.Bind(Source, Root, 'data', [TMountFlag.ReadOnly]);
  TMounts.Bind(Source, Root, 'plain', [TMountFlag.ReadOnly], False);
  TMounts.Bind(Source + '/file', Root, 'file');
  WriteLn(Root.ReadAllText('file'));
  Fails(procedure begin TMounts.Bind(Source, Root, 'file'); end);
  Fails(procedure begin TMounts.Bind(Source + '/file', Root, 'plain'); end);
  ShowMounts('bound');
  TMounts.Unmount(Root, 'file');
  TMounts.Unmount(Root, 'plain');
  TMounts.Unmount(Root, 'data', True);
  // All mounts below too, without flags
  TMounts.Bind(Source, Root, 'data');
  TMounts.Unmount(Root, 'data/below');
  TMounts.Unmount(Root, 'data');
  TMounts.Unmount(Source, True);
end;

// While another process keeps replacing `d` with a link that leads out, and back.
procedure TestRace(const Root: TDirectoryScope);
const
  Enough = 50;
  Limit = 20000;
begin
  TMounts.Mount('tmpfs', 'outside', Work + '/out/sub', []);
  TMounts.Mount('tmpfs', 'source', Work + '/source', []);
  var Swapper := TCommand.CreateRole('swapper', [Work]).KillOnParentExit.Spawn;
  var Mounted := 0;
  var Refused := 0;
  var Tries := 0;
  while ((Mounted < Enough) or (Refused < Enough)) and (Tries < Limit) do
  begin
    Inc(Tries);
    try
      if Odd(Tries) then
        TMounts.Mount('tmpfs', 'inside', Root, 'd/sub', [])
      else
        TMounts.Bind(Work + '/source', Root, 'd/sub');
      Inc(Mounted);
    except
      // `d` is a link, or missing for a moment
      on EInOutError do
        Inc(Refused);
    end;
    try
      TMounts.Unmount(Root, 'd/sub');
    except
      on EInOutError do
        Inc(Refused);
    end;
    if CountOf(Work + '/out/sub') <> 1 then
    begin
      WriteLn('a mount outside has changed');
      Break;
    end;
  end;
  Swapper.Kill;
  Swapper.Wait;
  WriteLn('met both: ', Tries < Limit);
  WriteLn('outside after the race: ', CountOf(Work + '/out/sub'));
end;

// Replaces the directory until it is killed.
procedure Swap;
begin
  var Root := TDirectoryScope.Create(Work + '/root');
  while True do
  begin
    Root.Move('d', 'held');
    Root.Move('evil', 'd');
    Root.Move('d', 'evil');
    Root.Move('held', 'd');
  end;
end;

procedure RunInside;
begin
  for var Name in ['root/data', 'root/plain', 'root/d/sub', 'out/sub'] do
    ForceDirectories(Work + '/' + Name);
  var Root := TDirectoryScope.Create(Work + '/root');
  Root.WriteAllText('file', '');
  Root.CreateSymLink('link', 'data');
  Root.CreateSymLink('evil', '../out');
  Root.CreateSymLink('absolute', Work + '/root/data');

  TestLinks(Root);
  TestBind(Root);
  TestRace(Root);

  // Only a directory of the host can be mounted on
  TFileSystem.Install(TMemoryFileSystem.Create);
  TDirectory.CreateDirectory('/box/data');
  var Memory := TDirectoryScope.Create('/box');
  TFileSystem.Uninstall;
  Fails(procedure begin TMounts.Mount('tmpfs', 'x', Memory, 'data', []); end);
  Fails(procedure begin TMounts.Unmount(Memory, 'data'); end);

  // Without the /proc of the kernel, Bind alone goes on. An image may have links in its place
  var Fake := Work + '/fake';
  ForceDirectories(Fake + '/self/fd');
  for var I := 0 to 99 do
    TFile.CreateSymLink(Fake + '/self/fd/' + IntToStr(I), Work + '/out');
  // A user namespace may hide the /proc it was given, but not unmount it
  TMounts.Bind(Fake, '/proc');
  Fails(procedure begin TMounts.Mount('tmpfs', 'x', Root, 'data', []); end);
  TMounts.Bind(Work + '/out', Root, 'data');
  WriteLn('without /proc: ', Root.Exists('data/sub'));
  Fails(procedure begin TMounts.Unmount(Root, 'data'); end);
  TMounts.Unmount(Work + '/root/data', True);
  TMounts.Unmount('/proc');
  WriteLn('outside: ', CountOf(Work + '/out'), ' ', CountOf(Work + '/out/sub'));
end;

begin
  Work := ParamStr(1);
  if TAppWorker.Role = 'inside' then
    RunInside
  else if TAppWorker.Role = 'swapper' then
    Swap
  else
  begin
    Work := GetCurrentDir + '/work';
    ForceDirectories(Work);
    WriteLn(TCommand.CreateRole('inside', [Work]).NewNamespaces([TNamespace.Mount]).Status.ToString);
  end;
end.
