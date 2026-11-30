// puy-test: test-net, clock=0
program PollLoopback;

// A TPoll waits for a TCP listener, its connections and a UDP socket of the runner's loopback
// network: Wait returns what is ready with its tag, an empty array at the deadline, and
// Modify and Remove change what it waits for.
uses
  System.SysUtils, Puy.IO, Puy.IO.Poll, Puy.Net.Sockets, Puy.Platform, Puy.Tasks;

procedure Show(const Title: string; const Ready: TArray<TPollReady>);
begin
  var Line := Title + ':';
  for var R in Ready do
  begin
    Line := Line + ' ' + IntToStr(R.Tag);
    if TPollEvent.Read in R.Events then
      Line := Line + 'r';
    if TPollEvent.Write in R.Events then
      Line := Line + 'w';
  end;
  WriteLn(Line);
end;

begin
  var Poll := TPoll.Create;
  // The runner's host has no reactor of its own to report.
  WriteLn('backend: ', Poll.Backend = TCapabilities.IOBackend);
  var Listener := TTcpListener.Listen(TIPEndPoint.Create(TIPAddress.Loopback, 0));
  Poll.Add(Listener, [TPollEvent.Read], 1);
  WriteLn('count: ', Poll.Count);
  Show('idle', Poll.Wait(0));
  Show('deadline', Poll.Wait(50));

  var Client := TTcpClient.Connect(Listener.LocalEndPoint);
  Show('connected', Poll.Wait);
  var Server := Listener.Accept;
  Poll.Add(Server, [TPollEvent.Read, TPollEvent.Write], 2);
  Show('accepted', Poll.Wait(0));

  // Waiting only to read, the connection is not ready until the client writes.
  Poll.Modify(Server, [TPollEvent.Read]);
  Show('read only', Poll.Wait(0));
  var Writer := TTask.Future(
    procedure
    begin
      Sleep(10);
      Client.WriteText('hello');
    end);
  Show('data', Poll.Wait);
  Writer.Wait;
  var Buffer: TBytes;
  SetLength(Buffer, 16);
  WriteLn('read: ', Server.Read(Buffer, 0, Length(Buffer)));
  Show('drained', Poll.Wait(0));

  // The end of the stream is ready to read.
  Client.ShutdownWrite;
  Show('end', Poll.Wait(0));
  WriteLn('read: ', Server.Read(Buffer, 0, Length(Buffer)));

  var Udp := TUdpSocket.Bind(TIPEndPoint.Create(TIPAddress.Loopback, 0));
  Poll.Remove(Server);
  Poll.Add(Udp, [TPollEvent.Read], 3);
  Show('udp idle', Poll.Wait(0));
  Udp.SendTo([1, 2], Udp.LocalEndPoint);
  Show('datagram', Poll.Wait(0));
  var From: TIPEndPoint;
  WriteLn('received: ', Length(Udp.ReceiveFrom(From)), ' from itself: ',
    From.Port = Udp.LocalEndPoint.Port);
  Show('udp drained', Poll.Wait(0));
  WriteLn('count: ', Poll.Count);
end.
