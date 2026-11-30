// puy-test: test-net, clock=0
program TcpLoopback;

// A listener and clients exchange data over the runner's loopback network, one task per
// connection. Shutting down the write side gives the peer the end of the stream.
uses
  System.SysUtils, System.Classes, Puy.Net.Sockets, Puy.Tasks;

function ReadAll(Stream: TTcpClient): string;
begin
  Result := '';
  var Buffer: TBytes;
  SetLength(Buffer, 3);
  var Count := Stream.Read(Buffer, Length(Buffer));
  while Count > 0 do
  begin
    Result := Result + TEncoding.UTF8.GetString(Buffer, 0, Count);
    Count := Stream.Read(Buffer, Length(Buffer));
  end;
end;

procedure Exchange(Listener: TTcpListener; const Target: TIPEndPoint);
begin
  var Server := TTask.Future<string>(
    function: string
    begin
      var Connection := Listener.Accept;
      var Request := ReadAll(Connection);
      Connection.WriteText('echo: ' + Request);
      Connection.Close;
      Result := Request + ' from ' + Connection.ClassName;
    end);
  var Client := TTcpClient.Connect(Target);
  WriteLn('local ', Client.LocalEndPoint.ToString, ' remote ', Client.RemoteEndPoint.ToString);
  Client.WriteText('hello, ');
  Client.WriteText(Target.ToString);
  Client.ShutdownWrite;
  WriteLn('server got: ', Server.Value);
  WriteLn('client got: ', ReadAll(Client));
  var Rest: TBytes;
  SetLength(Rest, 1);
  WriteLn('end again: ', Client.Read(Rest, 1));
  Client.Close;
end;

begin
  var Listener := TTcpListener.Listen(0);
  WriteLn('listening on ', Listener.LocalEndPoint.ToString);
  var Port := Listener.LocalEndPoint.Port;
  Exchange(Listener, TIPEndPoint.Create(TIPAddress.Loopback, Port));
  Exchange(Listener, TIPEndPoint.Create(TIPAddress.IPv6Loopback, Port));

  // The accepted side sees the client's address; both sides can talk at once.
  var Accepted := TTask.Future<TTcpClient>(
    function: TTcpClient
    begin
      Result := Listener.Accept(1000);
    end);
  var Client := TTcpClient.Connect(TIPEndPoint.Parse('127.0.0.1:' + IntToStr(Port)), 1000);
  var Server := Accepted.Value;
  WriteLn('accepted ', Server.RemoteEndPoint.ToString, ' at ', Server.LocalEndPoint.ToString);
  Server.WriteText('a');
  Client.WriteText('b');
  var Data: TBytes;
  SetLength(Data, 1);
  Client.ReadBuffer(Data, 1);
  Write(Chr(Data[0]));
  Server.ReadBuffer(Data, 1);
  WriteLn(Chr(Data[0]));

  // A listener bound to the IPv4 loopback keeps its own port.
  var Local := TTcpListener.Listen(TIPEndPoint.Parse('127.0.0.1:8080'), 1);
  WriteLn('listening on ', Local.LocalEndPoint.ToString);
  Local.Close;
  Local.Close;
  Listener.Close;
end.
