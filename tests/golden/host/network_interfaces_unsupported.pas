// puy-test: no-net, absent=unsupported
program NetworkInterfacesUnsupported;

uses
  System.SysUtils, Puy.Net.Sockets;

begin
  // Targets without the network (WASI) cannot tell, which is not the same as no interfaces.
  try
    WriteLn(Length(TNetworkInterface.All));
  except
    on E: ENotSupportedException do WriteLn(E.ErrorKind, ': ', E.Message);
  end;
end.
