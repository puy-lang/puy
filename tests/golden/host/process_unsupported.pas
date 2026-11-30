// puy-test: no-process, absent=unsupported
program ProcessUnsupported;

// A host without process control reports it as unsupported.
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
