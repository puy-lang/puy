// puy-test: test-net=resolve
program NetworkInterfacesWithoutOps;

// A host can have a network and leave the interfaces to the default Net implementation, as the
// browser does.
uses
  System.SysUtils, Puy.Net.Sockets;

begin
  WriteLn('resolved ', TDns.Resolve('localhost')[0].ToString);
  try
    WriteLn(Length(TNetworkInterface.All));
  except
    on E: ENotSupportedException do WriteLn(E.ClassName, ' ', E.ErrorKind, ': ', E.Message);
  end;
end.
