// puy-test: no-net, absent=unsupported
program TcpUnsupported;

uses
  System.SysUtils, Puy.Net.Sockets;

begin
  // Targets without the network reject connecting and listening.
  try
    TTcpClient.Connect(TIPEndPoint.Parse('127.0.0.1:80'));
  except
    on E: ENotSupportedException do WriteLn('connect ', E.ErrorKind, ': ', E.Message);
  end;
  try
    TTcpListener.Listen(0);
  except
    on E: ENotSupportedException do WriteLn('listen ', E.ErrorKind, ': ', E.Message);
  end;
end.
