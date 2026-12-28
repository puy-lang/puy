program Main;

// Only Linux has what Puy.Containers does: every call is refused elsewhere, and a path of Windows
// is not escaped for overlay.
uses
  Puy.Containers, Puy.Paths, System.SysUtils;

procedure Fails(const Run: TProc);
begin
  try
    Run();
    WriteLn('nothing failed');
  except
    on E: ENotSupportedException do
      WriteLn(E.Message.Replace('.\', './'));
  end;
end;

begin
  Fails(procedure begin TMounts.Mount('tmpfs', 'box', '/mnt', []); end);
  Fails(procedure begin TMounts.Bind('/a', '/b'); end);
  Fails(procedure begin TMounts.Unmount('/mnt'); end);
  var Here := TDirectoryScope.Create('.');
  Fails(procedure begin TMounts.Mount('tmpfs', 'box', Here, 'x', []); end);
  Fails(procedure begin TMounts.Bind('/a', Here, 'x'); end);
  Fails(procedure begin TMounts.Unmount(Here, 'x'); end);
  Fails(procedure begin TMounts.MakePrivate; end);
  Fails(procedure begin TMounts.List; end);
  Fails(procedure begin TMounts.OverlayPath('C:\box'); end);
  Fails(procedure begin TContainer.SwitchRoot('/mnt'); end);
  Fails(procedure begin TContainer.SetHostName('box'); end);
  Fails(procedure begin TContainer.MakeCharDevice('/dev/x', 1, 3); end);
  Fails(procedure begin TContainer.MakeBlockDevice('/dev/x', 7, 0); end);
end.
