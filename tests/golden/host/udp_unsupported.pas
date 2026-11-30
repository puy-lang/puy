// puy-test: no-net, absent=unsupported
program UdpUnsupported;

uses
  System.SysUtils, Puy.Net.Sockets;

begin
  // Targets without the network reject binding.
  try
    TUdpSocket.Bind(0);
  except
    on E: ENotSupportedException do WriteLn('bind ', E.ErrorKind, ': ', E.Message);
  end;
end.
