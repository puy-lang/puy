// puy-test: test-pipes=windows
program NamedPipeWindows;

// The Windows namespace keeps a full pipe name as given, refuses Unix paths and has no FIFOs.
uses
  System.SysUtils, Puy.IO.Pipes;

procedure TryListen(const Name: string);
begin
  try
    WriteLn(TNamedPipeListener.Listen(Name).Path);
  except
    on E: Exception do WriteLn(E.ClassName, ': ', E.Message);
  end;
end;

begin
  TryListen('svc');
  TryListen('\\.\PIPE\Other App');
  TryListen('\\.\pipe\');
  TryListen('/tmp/app.sock');
  // The full path may have 256 UTF-16 units: the prefix takes 9.
  TryListen(StringOfChar('w', 247));
  TryListen(StringOfChar('w', 248));
  try
    TFifo.Create('/tmp/fifo');
  except
    on E: ENotSupportedException do WriteLn(E.ClassName, ' ', E.ErrorKind, ': ', E.Message);
  end;
end.
