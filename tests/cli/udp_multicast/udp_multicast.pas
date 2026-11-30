program UdpMulticast;

// Broadcast and multicast on the OS network (docs/spec/stdlib/Puy.Net.Sockets 6.4). They need a
// multicast route and, on macOS, the local network permission, so this case runs on Linux only
// (udp_multicast.os); the runner's network covers them everywhere (golden/host/udp_loopback).
uses
  System.SysUtils, Puy.Net.Sockets;

function Text(const Bytes: TBytes): string;
begin
  Result := TEncoding.UTF8.GetString(Bytes);
end;

function Data(const S: string): TBytes;
begin
  Result := TEncoding.UTF8.GetBytes(S);
end;

begin
  var Sender := TUdpSocket.Bind(0, TAddressFamily.IPv4);

  // Broadcast needs the option.
  try
    Sender.SendTo(Data('all'), TIPEndPoint.Parse('255.255.255.255:9'));
  except
    on E: ESocketError do WriteLn('broadcast without the option: ', E.ErrorKind);
  end;
  Sender.Broadcast := True;
  WriteLn('Broadcast=', Sender.Broadcast);

  // Multicast on the interface the OS chooses, looped back to this host, until the member
  // leaves.
  var Member := TUdpSocket.Bind(0, TAddressFamily.IPv4);
  Member.ReadTimeout := 5000;
  var Group := TIPAddress.Parse('239.255.77.1');
  var GroupEnd := TIPEndPoint.Create(Group, Member.LocalEndPoint.Port);
  Member.JoinMulticastGroup(Group);
  Sender.SendTo(Data('group'), GroupEnd);
  var From: TIPEndPoint;
  WriteLn('member got ''', Text(Member.ReceiveFrom(From)), ''' from the sender: ',
    From.Port = Sender.LocalEndPoint.Port);
  Member.LeaveMulticastGroup(Group);
  Sender.SendTo(Data('after leaving'), GroupEnd);
  Member.ReadTimeout := 200;
  try
    Member.ReceiveFrom(From);
    WriteLn('received after leaving');
  except
    on E: ETimeoutError do WriteLn('nothing after leaving');
  end;
end.
