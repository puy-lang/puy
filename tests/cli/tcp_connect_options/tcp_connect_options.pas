program TcpConnectOptions;

// The native host connects by name over the OS loopback and reads and writes the socket
// options. Buffer sizes are the OS's own (Linux doubles what is set), so the output shows only
// what does not depend on the OS.
uses
  System.SysUtils, System.Classes, Puy.Net.Sockets, Puy.Tasks;

procedure ShowOptions(const Name: string; Client: TTcpClient);
begin
  WriteLn(Name, ': NoDelay ', Client.NoDelay, ', KeepAlive ', Client.KeepAlive, ', buffers ',
    (Client.SendBufferSize > 0) and (Client.ReceiveBufferSize > 0));
end;

begin
  var Listener := TTcpListener.Listen(0);
  var Port := Listener.LocalEndPoint.Port;
  var Accepted := TTask.Future<TTcpClient>(
    function: TTcpClient
    begin
      Result := Listener.Accept(10000);
    end);
  // localhost resolves to the IPv4 or IPv6 loopback, or both; the listener takes either.
  var Client := TTcpClient.Connect('localhost', Port, 10000);
  var Server := Accepted.Value;
  WriteLn('connected: ', Client.RemoteEndPoint.Address.IsLoopback);
  ShowOptions('client', Client);
  ShowOptions('server', Server);

  Client.NoDelay := False;
  Client.KeepAlive := 30;
  Server.KeepAlive := -1;
  Client.SendBufferSize := 65536;
  Client.ReceiveBufferSize := 65536;
  ShowOptions('client', Client);
  ShowOptions('server', Server);
  WriteLn('sizes at least as set: ',
    (Client.SendBufferSize >= 65536) and (Client.ReceiveBufferSize >= 65536));

  Client.WriteText('ping');
  var Data: TBytes;
  SetLength(Data, 4);
  Server.ReadBuffer(Data, 4);
  WriteLn('server got: ', TEncoding.UTF8.GetString(Data));
  Client.Close;
  Server.Close;

  // Every address of the name refuses once the listener is closed.
  Listener.Close;
  try
    TTcpClient.Connect('localhost', Port, 10000);
  except
    on E: ESocketError do
      WriteLn(E.ClassName, ' ', E.ErrorKind);
  end;
end.
