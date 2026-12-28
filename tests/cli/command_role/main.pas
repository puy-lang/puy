program Main;

// TCommand.CreateRole (docs/spec/stdlib/Puy.Process/README.md 2.5): the program starts itself
// with a role, which EnvClear and Env do not take away, and without a connection to its parent.
uses
  Puy.Process, Puy.Workers, System.SysUtils;

begin
  if TAppWorker.Role <> '' then
  begin
    WriteLn('role ', TAppWorker.Role, ', parent ', TAppWorker.Parent = nil);
    for var I := 1 to ParamCount do
      WriteLn('arg ', ParamStr(I));
    WriteLn('A=', GetEnvironmentVariable('A'), ' B=', GetEnvironmentVariable('B'));
    if TAppWorker.Role = 'first' then
      // A child does not take over the role
      Write(TCommand.CreateSelf.Arg('plain').Output.StdoutText);
    Exit;
  end;
  if ParamStr(1) = 'plain' then
  begin
    WriteLn('role "', TAppWorker.Role, '"');
    Exit;
  end;
  Write(TCommand.CreateRole('first', ['x', 'a b']).Env('A', '1').Output.StdoutText);
  // Windows needs some variables of the system to start a program
  var Bare := TCommand.CreateRole('second', []).Env('A', '1').EnvClear.Env('B', '2').Arg('y');
  var SystemRoot := GetEnvironmentVariable('SystemRoot');
  if SystemRoot <> '' then
    Bare.Env('SystemRoot', SystemRoot);
  Write(Bare.Output.StdoutText);
  try
    TCommand.CreateRole('a b', []);
  except
    on E: EArgumentException do
      WriteLn(E.Message);
  end;
end.
