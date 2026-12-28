program Main;

// Windows cannot replace a process.
uses
  Puy.Process, System.SysUtils;

begin
  try
    TCommand.Create('cmd.exe').Exec;
  except
    on E: ENotSupportedException do
      WriteLn(E.Message);
  end;
end.
