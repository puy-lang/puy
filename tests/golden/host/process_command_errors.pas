program ProcessCommandErrors;

// Builder validation happens when an invalid value is supplied.
uses
  System.SysUtils, Puy.Process;

procedure Check(const Proc: TProc);
begin
  try
    Proc;
  except
    on E: EArgumentException do WriteLn(E.ClassName, ': ', E.Message);
  end;
end;

begin
  var Command := TCommand.Create('unused');
  Check(procedure begin TCommand.Create(''); end);
  Check(procedure begin TCommand.Create('a'#0'b'); end);
  Check(procedure begin Command.Arg('a'#0'b'); end);
  Check(procedure begin Command.Args(['first', #0]); end);
  Check(procedure begin Command.Env('A=B', 'a'); end);
  Check(procedure begin Command.EnvRemove('A=B'); end);
  Check(procedure begin Command.Env('X', 'a'#0'b'); end);
  Check(procedure begin Command.Dir(''); end);
  Check(procedure begin Command.Dir('a'#0'b'); end);
end.
