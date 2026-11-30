// puy-test: no-process, absent=unsupported
program PipeUnsupported;

// A host without process control reports it as unsupported.
uses
  System.SysUtils, Puy.IO.Pipes, Puy.Platform;

begin
  WriteLn(TCapabilities.Process, ' ', TCapabilities.Status(TCapability.Process));
  var Reader: TPipeReader;
  var Writer: TPipeWriter;
  try
    TPipe.Create(Reader, Writer);
  except
    on E: ENotSupportedException do WriteLn(E.ErrorKind, ': ', E.Message);
  end;
end.
