program UdpLoopback;

// Datagrams on the OS loopback: exchange, cut datagrams, connected sockets and a peer's closed
// port, and the options (docs/spec/stdlib/Puy.Net.Sockets 6). Broadcast and multicast, which
// need routes and permissions some machines lack, are in udp_multicast.
uses
  System.SysUtils, Puy.Net.Sockets, Puy.Tasks;

function Text(const Bytes: TBytes): string;
begin
  Result := TEncoding.UTF8.GetString(Bytes);
end;

function Data(const S: string): TBytes;
begin
  Result := TEncoding.UTF8.GetBytes(S);
end;

function Loopback(Socket: TUdpSocket): TIPEndPoint;
begin
  Result := TIPEndPoint.Create(TIPAddress.Loopback, Socket.LocalEndPoint.Port);
end;

begin
  var Server := TUdpSocket.Bind(TIPEndPoint.Parse('127.0.0.1:0'));
  var Client := TUdpSocket.Bind(0, TAddressFamily.IPv4);
  Server.ReadTimeout := 5000;
  Client.ReadTimeout := 5000;
  Client.SendTo(Data('ping'), Loopback(Server));
  var From: TIPEndPoint;
  WriteLn('server got ''', Text(Server.ReceiveFrom(From)), ''' from the client: ',
    From = Loopback(Client));
  Server.SendTo(Data('pong'), From);
  WriteLn('client got ''', Text(Client.ReceiveFrom(From)), '''');

  // A receive that waits before the datagram is sent wakes when it arrives, twice in a row
  // (the readiness must be armed again after the first wait).
  for var Round := 1 to 2 do
  begin
    var Waiting := TTask.Future<string>(
      function: string
      begin
        var Source: TIPEndPoint;
        Result := Text(Server.ReceiveFrom(Source)) + ' from the client: ' +
          BoolToStr(Source = Loopback(Client), True);
      end);
    TTask.Yield;
    Client.SendTo(Data('late ' + IntToStr(Round)), Loopback(Server));
    WriteLn('waited for ', Waiting.Value);
  end;

  // A datagram longer than MaxSize is cut, and the next one is whole.
  Client.SendTo(Data('0123456789'), Loopback(Server));
  Client.SendTo(Data('abc'), Loopback(Server));
  WriteLn('cut: ''', Text(Server.ReceiveFrom(From, 4)), '''');
  WriteLn('whole: ''', Text(Server.ReceiveFrom(From)), '''');

  // A closed port does not fail an unconnected socket, but fails a connected one.
  var Closed := TUdpSocket.Bind(TIPEndPoint.Parse('127.0.0.1:0'));
  var ClosedEnd := Loopback(Closed);
  Closed.Close;
  Server.SendTo(Data('lost'), ClosedEnd);
  Client.SendTo(Data('after'), Loopback(Server));
  WriteLn('unconnected got ''', Text(Server.ReceiveFrom(From)), '''');
  var Connected := TUdpSocket.Bind(0, TAddressFamily.IPv4);
  Connected.ReadTimeout := 5000;
  Connected.Connect(ClosedEnd);
  Connected.Send(Data('lost'));
  try
    Connected.Receive;
  except
    on E: ESocketError do WriteLn('connected: ', E.ErrorKind);
  end;
  Connected.Connect(Loopback(Server));
  Connected.Send(Data('hello'));
  WriteLn('server got ''', Text(Server.ReceiveFrom(From)), '''');
  Server.SendTo(Data('reply'), From);
  WriteLn('connected got ''', Text(Connected.Receive), '''');

  // Options: the defaults every OS shares, and values read back as written.
  WriteLn('Broadcast=', Client.Broadcast, ' MulticastTtl=', Client.MulticastTtl,
    ' MulticastLoopback=', Client.MulticastLoopback);
  Client.Broadcast := True;
  Client.Ttl := 5;
  Client.MulticastTtl := 2;
  Client.MulticastLoopback := False;
  WriteLn('Broadcast=', Client.Broadcast, ' Ttl=', Client.Ttl, ' MulticastTtl=', Client.MulticastTtl,
    ' MulticastLoopback=', Client.MulticastLoopback);
end.
