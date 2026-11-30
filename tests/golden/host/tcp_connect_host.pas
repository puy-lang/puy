// puy-test: test-net, clock=0
program TcpConnectHost;

// TTcpClient.Connect(Host, Port) resolves the name and tries its addresses with Happy Eyeballs
// (docs/spec/stdlib/Puy.Net.Sockets/README.md 5.2): the families alternate, the next attempt
// starts when the one before fails or stays silent for 250 ms, and the first to connect wins.
// The runner's clock moves only to the timers, so the elapsed times are exact.
uses
  System.SysUtils, System.Diagnostics, Puy.Net.Sockets, Puy.Tasks;

procedure Show(E: Exception);
begin
  if E is EInOutError then
    WriteLn(E.ClassName, ' ', EInOutError(E).ErrorKind, ': ', E.Message)
  else
    WriteLn(E.ClassName, ': ', E.Message);
end;

procedure Connect(const Host: string; Port: Word; Timeout: Integer = -1);
begin
  var Watch := TStopwatch.StartNew;
  try
    var Client := TTcpClient.Connect(Host, Port, Timeout);
    WriteLn(Host, ': ', Client.RemoteEndPoint.ToString, ' after ', Watch.ElapsedMilliseconds, ' ms');
    Client.Close;
  except
    on E: Exception do
    begin
      Write(Host, ' after ', Watch.ElapsedMilliseconds, ' ms: ');
      Show(E);
    end;
  end;
end;

begin
  var Listener := TTcpListener.Listen(0);
  var Port := Listener.LocalEndPoint.Port;
  // A literal address and a name with one address: one attempt.
  Connect('127.0.0.1', Port);
  Connect('::1', Port);
  // The first address of the resolver's order answers at once.
  Connect('localhost', Port);
  Connect('ipv6-first.test', Port);
  // A silent first address: the next starts after 250 ms; the silent one is abandoned.
  Connect('silent-first.test', Port);
  // The families alternate: the IPv6 address comes second, ahead of the second silent IPv4.
  Connect('silent-pair.test', Port);
  // An unreachable first address: the next starts at once.
  Connect('unreachable-first.test', Port);

  // Every attempt fails: the failure of the first attempt, with the number of addresses.
  Listener.Close;
  Connect('localhost', Port);
  Connect('ipv6-first.test', Port);
  Connect('127.0.0.1', Port);
  // The deadline covers every attempt.
  Connect('silent.test', 80, 400);
  Connect('silent.test', 80, 0);
  // Name resolution and arguments.
  Connect('nowhere.test', 80);
  Connect('empty.test', 80);
  Connect('', 80);
  Connect('localhost', 80, -2);
end.
