// puy-test: test-net=resolve
program UnixWithoutSocketOps;

// A host can supply DNS and leave Unix sockets to the default Net implementation.
uses
  System.SysUtils, Puy.Net.Sockets;

begin
  var Addresses := TDns.Resolve('localhost');
  WriteLn('resolved ', Addresses[0].ToString);
  try
    TUnixClient.Connect('listener.sock');
  except
    on E: ENotSupportedException do WriteLn(E.ClassName, ' ', E.ErrorKind, ': ', E.Message);
  end;
  try
    TUnixListener.Listen('listener.sock');
  except
    on E: ENotSupportedException do WriteLn(E.ClassName, ' ', E.ErrorKind, ': ', E.Message);
  end;
end.
