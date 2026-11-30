// puy-test: no-process
program ProcessNoProcess;

// A host that withholds process control reports why and refuses child creation.
uses
  System.SysUtils, Puy.Process, Puy.Platform;

begin
  WriteLn(TCapabilities.Process, ' ', TCapabilities.Status(TCapability.Process));
  var Command := TCommand.Create('unused');
  try
    Command.Spawn;
  except
    on E: ENotSupportedException do WriteLn(E.ErrorKind, ': ', E.Message);
  end;
end.
