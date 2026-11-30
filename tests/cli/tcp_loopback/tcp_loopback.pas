program TcpLoopback;

// The native host connects, accepts, exchanges data and half-closes over the OS loopback.
// Ports come from the OS, so the output shows only what does not depend on them.
uses
  System.SysUtils, System.Classes, Puy.Net.Sockets, Puy.Tasks;

function ReadAll(Stream: TTcpClient): string;
begin
  Result := '';
  var Buffer: TBytes;
  SetLength(Buffer, 1024);
  var Count := Stream.Read(Buffer, Length(Buffer));
  while Count > 0 do
  begin
    Result := Result + TEncoding.UTF8.GetString(Buffer, 0, Count);
    Count := Stream.Read(Buffer, Length(Buffer));
  end;
end;

procedure Exchange(Listener: TTcpListener; const Text: string);
begin
  var Server := TTask.Future<string>(
    function: string
    begin
      var Connection := Listener.Accept(10000);
      Result := ReadAll(Connection);
      Connection.WriteText(UpperCase(Result));
      // The accepted side reports the client's address as IPv4.
      Assert(Connection.RemoteEndPoint.Address = TIPAddress.Loopback);
      Connection.Close;
    end);
  var Target := TIPEndPoint.Create(TIPAddress.Loopback, Listener.LocalEndPoint.Port);
  var Client := TTcpClient.Connect(Target, 10000);
  Assert(Client.RemoteEndPoint = Target);
  Assert(Client.LocalEndPoint.Address = TIPAddress.Loopback);
  Client.WriteText(Text);
  Client.ShutdownWrite;
  WriteLn('server got ', Server.Value, ', client got ', ReadAll(Client));
  Client.Close;
end;

begin
  // Both the dual-stack listener and one bound to the IPv4 loopback take IPv4 clients.
  var Any := TTcpListener.Listen(0);
  Assert(Any.LocalEndPoint.Address.IsUnspecified);
  Assert(Any.LocalEndPoint.Port <> 0);
  Exchange(Any, 'dual stack');
  var Local := TTcpListener.Listen(TIPEndPoint.Parse('127.0.0.1:0'), 4);
  Exchange(Local, 'loopback');

  var Taken := Local.LocalEndPoint;
  try
    TTcpListener.Listen(Taken);
  except
    on E: ESocketError do WriteLn(E.ErrorKind);
  end;
  Local.Close;
  try
    TTcpClient.Connect(Taken, 10000);
  except
    on E: ESocketError do WriteLn(E.ErrorKind);
  end;
end.
