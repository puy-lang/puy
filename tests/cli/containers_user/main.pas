program Main;

// A user without privileges makes the mounts and the root of a container in a user namespace, but
// no devices (docs/spec/stdlib/Puy.Containers/README.md 4).
uses
  Puy.Containers, Puy.Process, Puy.Workers, System.IOUtils, System.SysUtils;

procedure RunBox;
begin
  TMounts.Mount('tmpfs', 'box', '/tmp', ['mode=755']);
  // The flags of a mount from outside may not be taken away here
  TFile.WriteAllText('/tmp/null', '');
  TMounts.Bind('/dev/null', '/tmp/null', [TMountFlag.NoExec], False);
  TFile.WriteAllText('/tmp/null', 'gone');
  WriteLn('null: "', TFile.ReadAllText('/tmp/null'), '"');
  try
    TContainer.MakeCharDevice('/tmp/zero', 1, 5);
  except
    on E: EInOutError do
      WriteLn(E.Message);
  end;
  WriteLn('left: ', TFile.Exists('/tmp/zero'));
  TContainer.SetHostName('box');
  TContainer.SwitchRoot('/tmp');
  WriteLn('root: ', TFile.Exists('/null'));
end;

begin
  if TAppWorker.Role = 'box' then
    RunBox
  else if TAppWorker.Role = 'user' then
  begin
    try
      TMounts.Mount('tmpfs', 'box', '/tmp', []);
    except
      on E: EInOutError do
        WriteLn(E.ErrorKind, ': ', E.Message);
    end;
    WriteLn(TCommand.CreateRole('box', [])
      .NewNamespaces([TNamespace.User, TNamespace.Mount, TNamespace.Uts]).Status.ToString);
  end
  else
    TCommand.CreateRole('user', []).UserId(1234, 1235).Env('PUY_HOME', '/tmp/puy-none').Status;
end.
