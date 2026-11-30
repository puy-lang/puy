program PollBackendsIocp;

// With the select backend for the runtime on Windows, a TPoll cannot name IOCP: a handle is
// associated with one completion port, and the runtime's sockets would need a second one.
uses
  System.SysUtils, Puy.IO.Poll, Puy.Platform;

begin
  WriteLn('runtime: ', TCapabilities.IOBackend);
  try
    TPoll.Create(TIOBackend.IOCP);
  except
    on E: ENotSupportedException do
      WriteLn(E.Message);
  end;
end.
