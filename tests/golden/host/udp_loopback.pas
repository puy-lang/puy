// puy-test: test-net, clock=0
program UdpLoopback;

// Datagrams on the runner's loopback network: SendTo and ReceiveFrom in both families,
// connected sockets, broadcast, multicast groups and the options.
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

// Receives within a short time, or reports that nothing came.
procedure Expect(Socket: TUdpSocket; const What: string);
begin
  Socket.ReadTimeout := 50;
  try
    var From: TIPEndPoint;
    var Bytes := Socket.ReceiveFrom(From);
    WriteLn(What, ': ''', Text(Bytes), ''' from ', From.ToString);
  except
    on E: ETimeoutError do WriteLn(What, ': nothing');
  end;
  Socket.ReadTimeout := -1;
end;

begin
  // IPv4: a request and a reply.
  var Server := TUdpSocket.Bind(TIPEndPoint.Parse('127.0.0.1:0'));
  var Client := TUdpSocket.Bind(0, TAddressFamily.IPv4);
  WriteLn('server ', Server.LocalEndPoint.ToString, ', client ', Client.LocalEndPoint.ToString);
  Client.SendTo(Data('ping'), Server.LocalEndPoint);
  var From: TIPEndPoint;
  var Bytes := Server.ReceiveFrom(From);
  WriteLn('server got ''', Text(Bytes), ''' from ', From.ToString);
  Server.SendTo(Data('pong'), From);
  WriteLn('client got ''', Text(Client.ReceiveFrom(From)), ''' from ', From.ToString);

  // One receive takes one datagram, cut to MaxSize; the next one is whole. Empty ones count.
  Client.SendTo(Data('0123456789'), Server.LocalEndPoint);
  Client.SendTo(nil, Server.LocalEndPoint);
  Client.SendTo(Data('abc'), Server.LocalEndPoint);
  WriteLn('cut: ''', Text(Server.ReceiveFrom(From, 4)), '''');
  WriteLn('empty: ', Length(Server.ReceiveFrom(From)));
  WriteLn('whole: ''', Text(Server.ReceiveFrom(From)), '''');

  // A receive waits while other tasks run.
  var Waiting := TTask.Future<string>(
    function: string
    begin
      var Source: TIPEndPoint;
      Result := Text(Server.ReceiveFrom(Source)) + ''' from ' + Source.ToString;
    end);
  TTask.Yield;
  Client.SendTo(Data('later'), Server.LocalEndPoint);
  WriteLn('waited for ''', Waiting.Value);

  // IPv6, and the dual-stack socket of Bind(Port), which shows IPv4 sources as IPv4.
  var Six := TUdpSocket.Bind(TIPEndPoint.Parse('[::1]:0'));
  var Dual := TUdpSocket.Bind(0);
  WriteLn('six ', Six.LocalEndPoint.ToString, ', dual ', Dual.LocalEndPoint.ToString);
  Six.SendTo(Data('v6'), TIPEndPoint.Create(TIPAddress.IPv6Loopback, Dual.LocalEndPoint.Port));
  Expect(Dual, 'dual from IPv6');
  Client.SendTo(Data('v4'), TIPEndPoint.Create(TIPAddress.Loopback, Dual.LocalEndPoint.Port));
  Expect(Dual, 'dual from IPv4');
  Dual.SendTo(Data('back'), From);
  Expect(Client, 'client from dual');

  // A connected socket sends to its peer and receives from it only.
  var Peer := TUdpSocket.Bind(TIPEndPoint.Parse('127.0.0.1:0'));
  Client.Connect(Peer.LocalEndPoint);
  Client.Send(Data('to peer'));
  Expect(Peer, 'peer');
  var ClientEnd := TIPEndPoint.Create(TIPAddress.Loopback, Client.LocalEndPoint.Port);
  Server.SendTo(Data('stranger'), ClientEnd);
  Peer.SendTo(Data('from peer'), ClientEnd);
  WriteLn('connected got ''', Text(Client.Receive), '''');
  Client.ReadTimeout := 50;
  try
    Client.Receive;
  except
    on E: ETimeoutError do WriteLn('connected: nothing else');
  end;
  Client.ReadTimeout := -1;

  // Broadcast needs the option.
  var Listener := TUdpSocket.Bind(0, TAddressFamily.IPv4);
  var Everyone := TIPEndPoint.Create(TIPAddress.Parse('255.255.255.255'), Listener.LocalEndPoint.Port);
  var Caster := TUdpSocket.Bind(TIPEndPoint.Parse('127.0.0.1:0'));
  try
    Caster.SendTo(Data('all'), Everyone);
  except
    on E: ESocketError do WriteLn(E.ClassName, ' ', E.ErrorKind, ': ', E.Message);
  end;
  Caster.Broadcast := True;
  Caster.SendTo(Data('all'), Everyone);
  Expect(Listener, 'broadcast');

  // Multicast: members of the group receive while the sender loops back.
  var Group := TIPAddress.Parse('239.1.2.3');
  var GroupEnd := TIPEndPoint.Create(Group, Listener.LocalEndPoint.Port);
  Listener.JoinMulticastGroup(Group);
  Caster.SendTo(Data('group'), GroupEnd);
  Expect(Listener, 'member');
  Caster.MulticastLoopback := False;
  Caster.SendTo(Data('group'), GroupEnd);
  Expect(Listener, 'no loopback');
  Caster.MulticastLoopback := True;
  Listener.LeaveMulticastGroup(Group);
  Caster.SendTo(Data('group'), GroupEnd);
  Expect(Listener, 'left');
  var Group6 := TIPAddress.Parse('ff02::1:3');
  Dual.JoinMulticastGroup(Group6, 1);
  Six.SendTo(Data('group6'), TIPEndPoint.Create(Group6, Dual.LocalEndPoint.Port));
  Expect(Dual, 'member6');
  Dual.LeaveMulticastGroup(Group6, 1);

  // Options start with the defaults and read back as written.
  WriteLn('Broadcast=', Server.Broadcast, ' Ttl=', Server.Ttl, ' MulticastTtl=', Server.MulticastTtl,
    ' MulticastLoopback=', Server.MulticastLoopback);
  Server.Broadcast := True;
  Server.Ttl := 3;
  Server.MulticastTtl := 0;
  Server.MulticastLoopback := False;
  WriteLn('Broadcast=', Server.Broadcast, ' Ttl=', Server.Ttl, ' MulticastTtl=', Server.MulticastTtl,
    ' MulticastLoopback=', Server.MulticastLoopback);
  WriteLn('timeouts ', Server.ReadTimeout, ' ', Server.WriteTimeout);
end.
