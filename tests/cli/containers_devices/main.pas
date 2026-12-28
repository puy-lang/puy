program Main;

// Device files with exact permissions, in a mount of a new namespace. Only root of the machine may
// make them, not root of a user namespace (docs/spec/stdlib/Puy.Containers/README.md 4).
uses
  Puy.Containers, Puy.Process, Puy.Workers, System.IOUtils, System.SysUtils;

procedure Fails(const Run: TProc);
begin
  try
    Run();
    WriteLn('nothing failed');
  except
    on E: Exception do
      WriteLn(E.ClassName, ': ', E.Message.Replace(GetCurrentDir, ''));
  end;
end;

function Sh(const Script: string): string;
begin
  Result := Trim(TCommand.Create('/bin/sh').Args(['-c', Script]).Output(False).StdoutText);
end;

begin
  if TAppWorker.Role = '' then
  begin
    TCommand.CreateRole('inside', []).NewNamespaces([TNamespace.Mount]).Status;
    Exit;
  end;
  var Dir := GetCurrentDir + '/dev';
  ForceDirectories(Dir);
  // The file system of the test may forbid devices
  TMounts.Mount('tmpfs', 'dev', Dir, ['mode=755']);
  // The permissions are those asked for, whatever the umask is
  TContainer.MakeCharDevice(Dir + '/null', 1, 3);
  TContainer.MakeBlockDevice(Dir + '/disk', 7, 300);
  TContainer.MakeCharDevice(Dir + '/own', 1, 5, [TFilePermission.fpOwnerRead]);
  WriteLn(Sh('stat -c "%n %F %a %t:%T" ' + Dir + '/*').Replace(Dir, ''));
  TFile.WriteAllText(Dir + '/null', 'gone');
  WriteLn('null: "', TFile.ReadAllText(Dir + '/null'), '"');
  Fails(procedure begin TContainer.MakeCharDevice(Dir + '/null', 1, 3); end);
  Fails(procedure begin TContainer.MakeCharDevice('/none/null', 1, 3); end);
end.
