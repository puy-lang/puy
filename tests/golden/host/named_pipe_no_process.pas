// puy-test: no-process
program NamedPipeNoProcess;

// A host that withholds process control refuses named pipes and FIFOs after checking the
// arguments that need no host.
uses
  System.SysUtils, Puy.IO.Pipes;

procedure Show(E: Exception);
begin
  WriteLn(E.ClassName, ': ', E.Message);
end;

begin
  try
    TNamedPipe.Connect('', 0);
  except
    on E: Exception do Show(E);
  end;
  try
    TNamedPipe.Connect('svc');
  except
    on E: ENotSupportedException do WriteLn(E.ErrorKind, ': ', E.Message);
  end;
  try
    TNamedPipeListener.Listen('bad name');
  except
    on E: ENotSupportedException do WriteLn(E.ErrorKind, ': ', E.Message);
  end;
  try
    TFifo.Create('/tmp/fifo');
  except
    on E: ENotSupportedException do WriteLn(E.ErrorKind, ': ', E.Message);
  end;
  try
    TFifo.OpenWriter('/tmp/fifo');
  except
    on E: ENotSupportedException do WriteLn(E.ErrorKind, ': ', E.Message);
  end;
end.
