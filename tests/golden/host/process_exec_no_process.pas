// puy-test: no-process
program ProcessExecNoProcess;

// A host that withholds process control refuses to replace the program too.
uses
  System.SysUtils, Puy.Process;

begin
  var Command := TCommand.Create('unused');
  try
    Command.Exec;
  except
    on E: ENotSupportedException do WriteLn(E.ErrorKind, ': ', E.Message);
  end;
end.
