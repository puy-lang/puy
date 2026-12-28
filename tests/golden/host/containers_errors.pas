// puy-test: test-child
program ContainersErrors;

// Puy.Containers refuses wrong arguments before anything is done, on every system
// (docs/spec/stdlib/Puy.Containers/README.md 5).
uses
  Puy.Containers, Puy.Paths, Puy.Testing, System.IOUtils, System.SysUtils;

procedure Fails(const Run: TProc);
begin
  try
    Run();
    WriteLn('nothing');
  except
    on E: Exception do
      WriteLn(E.ClassName, ': ', E.Message);
  end;
end;

begin
  Fails(procedure begin TMounts.Mount('', 'a', '/b', []); end);
  Fails(procedure begin TMounts.Mount('tmpfs', '', '/b', []); end);
  Fails(procedure begin TMounts.Mount('tmpfs', 'a', '/b'#0'c', []); end);
  Fails(procedure begin TMounts.Mount('tmpfs', 'a', '/b', ['mode=755', '']); end);
  Fails(procedure begin TMounts.Mount('tmpfs', 'a', '/b', ['a=b,c']); end);
  // Only overlay takes an escaped comma, and an escaped backslash escapes nothing
  Fails(procedure begin TMounts.Mount('tmpfs', 'a', '/b', ['a=b\,c']); end);
  Fails(procedure begin TMounts.Mount('overlay', 'a', '/b', ['lowerdir=b\\,c']); end);
  // The kernel reads 4095 bytes: two for each of these characters, and the comma
  Fails(
    procedure
    begin
      TMounts.Mount('tmpfs', 'a', '/b', [StringOfChar('é', 1024), StringOfChar('é', 1024)]);
    end
  );
  Fails(procedure begin TMounts.Bind('', '/b'); end);
  Fails(procedure begin TMounts.Bind('/a', ''); end);
  Fails(procedure begin TMounts.Unmount(''); end);
  Fails(procedure begin TMounts.MakePrivate(''); end);
  Fails(procedure begin TMounts.OverlayPath(''); end);
  Fails(procedure begin TContainer.SwitchRoot(''); end);
  Fails(procedure begin TContainer.SetHostName(''); end);
  Fails(procedure begin TContainer.SetHostName(StringOfChar('a', 65)); end);
  Fails(procedure begin TContainer.MakeCharDevice('', 1, 3); end);
  Fails(procedure begin TContainer.MakeCharDevice('/x', 4096, 3); end);
  Fails(procedure begin TContainer.MakeBlockDevice('/x', 7, 1048576); end);

  // The same with the place as a name in a directory held open
  TFileSystem.Install(TMemoryFileSystem.Create);
  TDirectory.CreateDirectory('/box');
  var Box := TDirectoryScope.Create('/box');
  Fails(procedure begin TMounts.Mount('tmpfs', '', Box, 'x', []); end);
  Fails(procedure begin TMounts.Mount('tmpfs', 'a', nil, 'x', []); end);
  Fails(procedure begin TMounts.Mount('tmpfs', 'a', Box, '', []); end);
  Fails(procedure begin TMounts.Bind('/a', Box, 'x'#0); end);
  // The parent of what is mounted has to be in the directory
  Fails(procedure begin TMounts.Bind('/a', Box, '.'); end);
  Fails(procedure begin TMounts.Unmount(Box, 'x/..'); end);
  var Outside := TDirectoryScope.Create('/box', TScopeLinks.FollowOutside);
  Fails(procedure begin TMounts.Mount('tmpfs', 'a', Outside, 'x', []); end);
  Fails(procedure begin TMounts.Unmount(Outside, 'x'); end);
  Box.Close;
  Fails(procedure begin TMounts.Unmount(Box, 'x'); end);
end.
