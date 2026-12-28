program ContainersUnsupported;

// The browser compiles Puy.Containers and refuses its calls (docs/spec/stdlib/Puy.Containers 6).

uses
  Puy.Containers,
  System.SysUtils;

procedure Fails(const What: string; const Run: TProc);
begin
  try
    Run();
    WriteLn(What, ': nothing');
  except
    on E: Exception do
      WriteLn(What, ': ', E.ClassName, ': ', E.Message);
  end;
end;

begin
  Fails(
    'Mount',
    procedure
    begin
      TMounts.Mount('tmpfs', 'box', '/mnt', []);
    end
  );
  Fails(
    'List',
    procedure
    begin
      TMounts.List;
    end
  );
end.
