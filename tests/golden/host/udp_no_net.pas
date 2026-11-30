// puy-test: no-net
program UdpNoNet;

uses
  System.SysUtils, Puy.Net.Sockets;

begin
  // Withholding the network rejects binding.
  try
    TUdpSocket.Bind(0);
  except
    on E: ENotSupportedException do WriteLn('bind ', E.ErrorKind, ': ', E.Message);
  end;
end.
