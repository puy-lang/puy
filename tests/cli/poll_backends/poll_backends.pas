program PollBackends;

// A TPoll that names a backend other than the runtime's (poll and select beside epoll or
// kqueue) waits with sets of its own: the same loopback sockets and pipe as with the reactor,
// a connection read to the end, more data after that, a handle closed during a Wait and a
// Wait abandoned by its timeout. Each backend gives the same results.
uses
  System.SysUtils, Puy.IO, Puy.IO.Poll, Puy.IO.Pipes, Puy.Net.Sockets, Puy.Platform,
  Puy.Tasks;

var
  Lines: string;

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
  Lines := Lines + Line + sLineBreak;
end;

procedure Note(const Line: string);
begin
  Lines := Lines + Line + sLineBreak;
end;

function Exercise(Backend: TIOBackend): string;
begin
  Lines := '';
  var Poll := TPoll.Create(Backend);
  Note('backend: ' + BoolToStr(Poll.Backend = Backend, True));

  var Listener := TTcpListener.Listen(TIPEndPoint.Parse('127.0.0.1:0'));
  Poll.Add(Listener, [TPollEvent.Read], 1);
  Show('idle', Poll.Wait(20));
  var Client := TTcpClient.Connect(Listener.LocalEndPoint, 10000);
  Show('connecting', Poll.Wait(10000));
  var Server := Listener.Accept(10000);
  Show('accepted', Poll.Wait(20));
  Poll.Add(Server, [TPollEvent.Read], 2);
  Show('no data', Poll.Wait(0));
  Client.WriteText('hello');
  Show('data', Poll.Wait(10000));
  var Buffer: TBytes;
  SetLength(Buffer, 64);
  Note('read: ' + IntToStr(Server.Read(Buffer, 0, Length(Buffer))));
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
  Note('read: ' + IntToStr(Server.Read(Buffer, 0, Length(Buffer))));
  Client.Close;
  Show('closed by the peer', Poll.Wait(10000));
  Poll.Remove(Server);
  Poll.Remove(Listener);

  var Udp := TUdpSocket.Bind(TIPEndPoint.Parse('127.0.0.1:0'));
  Poll.Add(Udp, [TPollEvent.Read, TPollEvent.Write], 3);
  Show('udp writable', Poll.Wait(10000));
  Poll.Modify(Udp, [TPollEvent.Read]);
  Show('udp idle', Poll.Wait(20));
  Udp.SendTo([7], Udp.LocalEndPoint);
  Show('datagram', Poll.Wait(10000));
  var From: TIPEndPoint;
  Note('received: ' + IntToStr(Length(Udp.ReceiveFrom(From))) + ' from itself: ' +
    BoolToStr(From.Port = Udp.LocalEndPoint.Port, True));
  Poll.Remove(Udp);

  var Reader: TPipeReader;
  var Writer: TPipeWriter;
  TPipe.Create(Reader, Writer);
  Poll.Add(Reader, [TPollEvent.Read], 5);
  Show('empty pipe', Poll.Wait(20));
  Writer.WriteText('abc');
  Show('written', Poll.Wait(10000));
  Note('read: ' + IntToStr(Reader.Read(Buffer, 0, Length(Buffer))));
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
  Note('count: ' + IntToStr(Poll.Count));
  Result := Lines;
end;

begin
  var Native := TCapabilities.IOBackend;
  WriteLn('runtime is native: ', (Native = TIOBackend.Epoll) or (Native = TIOBackend.Kqueue));
  var First := Exercise(TIOBackend.Poll);
  Write(First);
  WriteLn('select gives the same: ', Exercise(TIOBackend.Select) = First);
  // Backends of other OSes are refused.
  try
    TPoll.Create(TIOBackend.IOCP);
  except
    on E: ENotSupportedException do
      WriteLn(E.Message);
  end;
end.
