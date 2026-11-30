// puy-test: test-net, clock=0
program UdpErrors;

// Failures of the host raise ESocketError with the kind; misuse of a socket raises EInOutError
// or argument errors.
uses
  System.SysUtils, Puy.Net.Sockets, Puy.Tasks;

procedure Show(E: Exception);
begin
  if E is EInOutError then
    WriteLn(E.ClassName, ' ', EInOutError(E).ErrorKind, ': ', E.Message)
  else
    WriteLn(E.ClassName, ': ', E.Message);
end;

function Data(const S: string): TBytes;
begin
  Result := TEncoding.UTF8.GetBytes(S);
end;

// Receives one datagram and shows its source.
procedure ReceiveOne(Socket: TUdpSocket; MaxSize: Integer = 65536);
begin
  var From: TIPEndPoint;
  Socket.ReceiveFrom(From, MaxSize);
  WriteLn('received from ', From.ToString);
end;

begin
  var Socket := TUdpSocket.Bind(TIPEndPoint.Parse('127.0.0.1:0'));
  var Port := Socket.LocalEndPoint.Port;

  // Failures of bind and send.
  try
    TUdpSocket.Bind(TIPEndPoint.Create(TIPAddress.Loopback, Port));
  except
    on E: ESocketError do Show(E);
  end;
  try
    TUdpSocket.Bind(TIPEndPoint.Parse('192.0.2.1:0'));
  except
    on E: ESocketError do Show(E);
  end;
  try
    Socket.SendTo(Data('x'), TIPEndPoint.Parse('192.0.2.1:9'));
  except
    on E: ESocketError do Show(E);
  end;
  try
    Socket.SendTo(Data('x'), TIPEndPoint.Parse('[::1]:9'));
  except
    on E: ESocketError do Show(E);
  end;
  // Only a dual-stack socket reaches the other family.
  var Bound6 := TUdpSocket.Bind(TIPEndPoint.Parse('[::1]:0'));
  try
    Bound6.SendTo(Data('x'), TIPEndPoint.Parse('127.0.0.1:9'));
  except
    on E: ESocketError do Show(E);
  end;
  try
    Bound6.Connect(TIPEndPoint.Parse('127.0.0.1:9'));
  except
    on E: ESocketError do Show(E);
  end;
  Bound6.Close;
  // A datagram to a port without a socket is dropped silently.
  Socket.SendTo(Data('x'), TIPEndPoint.Parse('127.0.0.1:9'));
  WriteLn('sent to a closed port');

  // A connected socket learns that the peer's port is closed on its next operation.
  var Connected := TUdpSocket.Bind(0, TAddressFamily.IPv4);
  Connected.Connect(TIPEndPoint.Parse('127.0.0.1:9'));
  Connected.Send(Data('x'));
  try
    Connected.Receive;
  except
    on E: ESocketError do Show(E);
  end;
  try
    Connected.Connect(TIPEndPoint.Parse('192.0.2.1:9'));
  except
    on E: ESocketError do Show(E);
  end;

  // Send and Receive need Connect; SendTo is for unconnected sockets.
  try
    Socket.Send(Data('x'));
  except
    on E: EInOutError do Show(E);
  end;
  try
    Socket.Receive;
  except
    on E: EInOutError do Show(E);
  end;
  try
    Connected.SendTo(Data('x'), TIPEndPoint.Parse('127.0.0.1:9'));
  except
    on E: EInOutError do Show(E);
  end;

  // Arguments.
  try
    ReceiveOne(Socket, 0);
  except
    on E: EArgumentOutOfRangeException do Show(E);
  end;
  try
    Socket.Receive(0);
  except
    on E: EArgumentOutOfRangeException do Show(E);
  end;
  try
    Socket.Ttl := 0;
  except
    on E: EArgumentOutOfRangeException do Show(E);
  end;
  try
    Socket.Ttl := 256;
  except
    on E: EArgumentOutOfRangeException do Show(E);
  end;
  try
    Socket.MulticastTtl := -1;
  except
    on E: EArgumentOutOfRangeException do Show(E);
  end;
  try
    Socket.MulticastTtl := 256;
  except
    on E: EArgumentOutOfRangeException do Show(E);
  end;
  try
    Socket.ReadTimeout := -2;
  except
    on E: EArgumentOutOfRangeException do Show(E);
  end;
  try
    Socket.WriteTimeout := -2;
  except
    on E: EArgumentOutOfRangeException do Show(E);
  end;
  WriteLn('Ttl=', Socket.Ttl, ' MulticastTtl=', Socket.MulticastTtl, ' ReadTimeout=', Socket.ReadTimeout);

  // Groups: a multicast address of the socket's family on an interface the host knows.
  var Six := TUdpSocket.Bind(TIPEndPoint.Parse('[::1]:0'));
  try
    Socket.JoinMulticastGroup(TIPAddress.Parse('192.0.2.1'));
  except
    on E: EArgumentException do Show(E);
  end;
  try
    Socket.JoinMulticastGroup(TIPAddress.Parse('ff02::1'));
  except
    on E: EArgumentException do Show(E);
  end;
  try
    Six.JoinMulticastGroup(TIPAddress.Parse('239.1.2.3'));
  except
    on E: EArgumentException do Show(E);
  end;
  try
    Socket.JoinMulticastGroup(TIPAddress.Parse('239.1.2.3'), -1);
  except
    on E: EArgumentOutOfRangeException do Show(E);
  end;
  try
    Socket.JoinMulticastGroup(TIPAddress.Parse('239.1.2.3'), 7);
  except
    on E: ESocketError do Show(E);
  end;
  Socket.JoinMulticastGroup(TIPAddress.Parse('239.1.2.3'));
  try
    Socket.JoinMulticastGroup(TIPAddress.Parse('239.1.2.3'));
  except
    on E: ESocketError do Show(E);
  end;
  try
    Socket.LeaveMulticastGroup(TIPAddress.Parse('239.1.2.4'));
  except
    on E: ESocketError do Show(E);
  end;
  try
    Socket.LeaveMulticastGroup(TIPAddress.Parse('10.0.0.1'));
  except
    on E: EArgumentException do Show(E);
  end;

  // The read deadline.
  Socket.ReadTimeout := 50;
  try
    ReceiveOne(Socket);
  except
    on E: ETimeoutError do Show(E);
  end;
  Socket.ReadTimeout := -1;

  // A socket closed while a receive waits, and use after Close.
  var Waiting := TTask.Future<string>(
    function: string
    begin
      try
        ReceiveOne(Socket);
        Result := 'received';
      except
        on E: EInOutError do Result := E.ClassName + ' ' + E.Message;
      end;
    end);
  TTask.Yield;
  Socket.Close;
  WriteLn('waiting: ', Waiting.Value);
  Socket.Close;
  try
    Socket.SendTo(Data('x'), TIPEndPoint.Parse('127.0.0.1:9'));
  except
    on E: EInOutError do Show(E);
  end;
  try
    ReceiveOne(Socket);
  except
    on E: EInOutError do Show(E);
  end;
  try
    Socket.Connect(TIPEndPoint.Parse('127.0.0.1:9'));
  except
    on E: EInOutError do Show(E);
  end;
  try
    Socket.JoinMulticastGroup(TIPAddress.Parse('239.1.2.3'));
  except
    on E: EInOutError do Show(E);
  end;
  try
    WriteLn(Socket.LocalEndPoint.ToString);
  except
    on E: EInOutError do Show(E);
  end;
  try
    WriteLn(Socket.Broadcast);
  except
    on E: EInOutError do Show(E);
  end;
  try
    WriteLn(Socket.ReadTimeout);
  except
    on E: EInOutError do Show(E);
  end;
  // The port is free again.
  WriteLn('rebound ', TUdpSocket.Bind(TIPEndPoint.Create(TIPAddress.Loopback, Port)).LocalEndPoint.ToString);
end.
