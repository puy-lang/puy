// puy-test: no-process
program PipeNoProcess;

// A host that withholds process control reports why and refuses pipe creation.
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
