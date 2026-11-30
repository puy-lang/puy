// puy-test: no-net, absent=unsupported
program UnixUnsupported;

uses
  System.SysUtils, Puy.Net.Sockets;

begin
  // Targets without the network reject connecting and listening.
  try
    TUnixClient.Connect('listener.sock');
  except
    on E: ENotSupportedException do WriteLn('connect ', E.ErrorKind, ': ', E.Message);
  end;
  try
    TUnixListener.Listen('listener.sock');
  except
    on E: ENotSupportedException do WriteLn('listen ', E.ErrorKind, ': ', E.Message);
  end;
end.
