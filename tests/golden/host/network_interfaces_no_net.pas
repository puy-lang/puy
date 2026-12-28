// puy-test: no-net
program NetworkInterfacesNoNet;

uses
  System.SysUtils, Puy.Net.Sockets;

begin
  // Withholding the network withholds the interfaces too.
  try
    WriteLn(Length(TNetworkInterface.All));
  except
    on E: ENotSupportedException do WriteLn(E.ErrorKind, ': ', E.Message);
  end;
end.
