// puy-test: test-net
program DnsResolve;

uses
  System.SysUtils, Puy.Net.Sockets, Puy.Platform;

procedure ShowAddresses(const Host: string);
begin
  var Addresses := TDns.Resolve(Host);
  WriteLn(Host, ' ', Length(Addresses));
  for var Address in Addresses do
    WriteLn(Address.Family, ' ', Address.ToString);
end;

begin
  // The fixed resolver exercises both families in a known order, without DNS traffic.
  WriteLn(TCapabilities.Network, ' ', TCapabilities.Status(TCapability.Network));
  ShowAddresses('example.test');
  ShowAddresses('localhost');
  ShowAddresses('192.0.2.20');
  ShowAddresses('2001:DB8::2');
  try
    TDns.Resolve('missing.test');
  except
    on E: ESocketError do WriteLn(E.ErrorKind, ' ', E.ErrorCode, ': ', E.Message);
  end;
  try
    TDns.Resolve('missing.test');
  except
    on E: EInOutError do WriteLn(E.ErrorKind, ': ', E.Message);
  end;
  try
    TDns.Resolve('');
  except
    on E: EArgumentException do WriteLn(E.Message);
  end;
end.
