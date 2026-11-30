// puy-test: no-net, absent=unsupported
program DnsUnsupported;

uses
  System.SysUtils, Puy.Net.Sockets, Puy.Platform;

begin
  // Targets without the network reject names and numeric addresses alike.
  WriteLn(TCapabilities.Network, ' ', TCapabilities.Status(TCapability.Network));
  var Hosts: TArray<string> := ['example.test', '192.0.2.1', '2001:db8::1'];
  for var Host in Hosts do
  begin
    try
      TDns.Resolve(Host);
    except
      on E: ENotSupportedException do WriteLn(Host, ' ', E.ErrorKind, ': ', E.Message);
    end;
  end;
end.
