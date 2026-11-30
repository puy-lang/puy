program PollSelect;

// With the select backend, a TPoll uses it too: a listener, its connection and a UDP socket
// become ready. (A TPoll naming another backend: tests/cli/poll_backends*.)
uses
  System.SysUtils, Puy.IO, Puy.IO.Poll, Puy.Net.Sockets, Puy.Platform;

begin
  Assert(TCapabilities.IOBackend = TIOBackend.Select);
  var Poll := TPoll.Create(TIOBackend.Select);
  WriteLn('backend: ', Poll.Backend);

  var Listener := TTcpListener.Listen(TIPEndPoint.Parse('127.0.0.1:0'));
  var Udp := TUdpSocket.Bind(TIPEndPoint.Parse('127.0.0.1:0'));
  Poll.Add(Listener, [TPollEvent.Read], 1);
  Poll.Add(Udp, [TPollEvent.Read], 2);
  WriteLn('idle: ', Length(Poll.Wait(20)));
  var Client := TTcpClient.Connect(Listener.LocalEndPoint, 10000);
  WriteLn('connecting: ', Poll.Wait(10000)[0].Tag);
  var Server := Listener.Accept(10000);
  Poll.Remove(Listener);
  Poll.Add(Server, [TPollEvent.Read], 3);
  Client.WriteText('x');
  WriteLn('data: ', Poll.Wait(10000)[0].Tag);
  var Buffer: TBytes;
  SetLength(Buffer, 4);
  Server.Read(Buffer, 0, Length(Buffer));
  Udp.SendTo([1], Udp.LocalEndPoint);
  WriteLn('datagram: ', Poll.Wait(10000)[0].Tag);
end.
