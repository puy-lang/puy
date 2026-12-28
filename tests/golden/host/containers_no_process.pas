// puy-test: no-process
program ContainersNoProcess;

// A host that withholds process control changes nothing of the process either.
uses
  System.SysUtils, Puy.Containers;

procedure Fails(const Run: TProc);
begin
  try
    Run();
    WriteLn('nothing');
  except
    on E: ENotSupportedException do
      WriteLn(E.ErrorKind, ': ', E.Message);
  end;
end;

begin
  Fails(procedure begin TMounts.Mount('tmpfs', 'a', '/b', []); end);
  Fails(procedure begin TMounts.List; end);
  Fails(procedure begin TMounts.OverlayPath('/a'); end);
  Fails(procedure begin TContainer.SwitchRoot('/b'); end);
end.
