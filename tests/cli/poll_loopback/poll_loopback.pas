program PollLoopback;

// A TPoll waits for real loopback sockets and an anonymous pipe through the runtime's
// reactor: a listener with a connection to accept, a connection with data, a UDP datagram,
// and the ends of a pipe. A connection read to the end is no longer ready until more data
// comes, and a handle closed during a Wait ends it.
uses
  System.SysUtils, Puy.IO, Puy.IO.Poll, Puy.IO.Pipes, Puy.Net.Sockets, Puy.Platform,
  Puy.Tasks;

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
  WriteLn('backend: ', (Poll.Backend = TCapabilities.IOBackend) and
    (Poll.Backend <> TIOBackend.Auto));

  var Listener := TTcpListener.Listen(TIPEndPoint.Parse('127.0.0.1:0'));
  Poll.Add(Listener, [TPollEvent.Read], 1);
  Show('idle', Poll.Wait(20));
  var Client := TTcpClient.Connect(Listener.LocalEndPoint, 10000);
  Show('connecting', Poll.Wait(10000));
  var Server := Listener.Accept(10000);
  Show('accepted', Poll.Wait(20));
  Poll.Add(Server, [TPollEvent.Read], 2);
  Show('no data', Poll.Wait(20));
  Client.WriteText('hello');
  Show('data', Poll.Wait(10000));
  var Buffer: TBytes;
  SetLength(Buffer, 64);
  WriteLn('read: ', Server.Read(Buffer, 0, Length(Buffer)));
  Show('drained', Poll.Wait(20));
  // After a read that took everything, more data still wakes a Wait.
  var More := TTask.Future(
    procedure
    begin
      Sleep(50);
      Client.WriteText('more');
    end);
  // A limit: should the task fail (its Sleep raises when the standard output it flushes is a
  // broken pipe), the program still ends instead of waiting for it forever.
  Show('more data', Poll.Wait(10000));
  More.Wait;
  WriteLn('read: ', Server.Read(Buffer, 0, Length(Buffer)));
  Client.Close;
  Show('closed by the peer', Poll.Wait(10000));
  WriteLn('read: ', Server.Read(Buffer, 0, Length(Buffer)));
  Poll.Remove(Server);
  Poll.Remove(Listener);

  var Udp := TUdpSocket.Bind(TIPEndPoint.Parse('127.0.0.1:0'));
  Poll.Add(Udp, [TPollEvent.Read], 3);
  Show('udp idle', Poll.Wait(20));
  Udp.SendTo([7], Udp.LocalEndPoint);
  Show('datagram', Poll.Wait(10000));
  var From: TIPEndPoint;
  WriteLn('received: ', Length(Udp.ReceiveFrom(From)), ' from itself: ',
    From.Port = Udp.LocalEndPoint.Port);
  Show('udp drained', Poll.Wait(20));
  Poll.Remove(Udp);

  var Reader: TPipeReader;
  var Writer: TPipeWriter;
  TPipe.Create(Reader, Writer);
  Poll.Add(Writer, [TPollEvent.Write], 4);
  Show('writable', Poll.Wait(10000));
  Poll.Remove(Writer);
  Poll.Add(Reader, [TPollEvent.Read], 5);
  Show('empty pipe', Poll.Wait(20));
  Writer.WriteText('abc');
  Show('written', Poll.Wait(10000));
  WriteLn('read: ', Reader.Read(Buffer, 0, Length(Buffer)));
  Writer.Close;
  Show('end', Poll.Wait(10000));

  // A direction the handle does not have never becomes ready, but closing it ends the Wait.
  Poll.Modify(Reader, [TPollEvent.Write]);
  var Closer := TTask.Future(
    procedure
    begin
      Sleep(50);
      Reader.Close;
    end);
  // A limit: should the task fail (its Sleep raises when the standard output it flushes is a
  // broken pipe), the program still ends instead of waiting for it forever.
  Show('closed while waiting', Poll.Wait(10000));
  Closer.Wait;
  WriteLn('count: ', Poll.Count);
  Show('nothing to wait for', Poll.Wait);
end.
