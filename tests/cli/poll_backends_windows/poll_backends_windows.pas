program PollBackendsWindows;

// Beside the IOCP reactor, a TPoll that names select waits with sets of its own on sockets: a
// listener, a connection with data, a UDP socket and a socket closed during a Wait. A pipe
// cannot be registered with it, and the poll backend is not available on Windows.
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
  WriteLn('runtime: ', TCapabilities.IOBackend);
  var Poll := TPoll.Create(TIOBackend.Select);
  WriteLn('backend: ', Poll.Backend);
  try
    TPoll.Create(TIOBackend.Poll);
  except
    on E: ENotSupportedException do
      WriteLn(E.Message);
  end;

  var Listener := TTcpListener.Listen(TIPEndPoint.Parse('127.0.0.1:0'));
  Poll.Add(Listener, [TPollEvent.Read], 1);
  Show('idle', Poll.Wait(20));
  var Client := TTcpClient.Connect(Listener.LocalEndPoint, 10000);
  Show('connecting', Poll.Wait(10000));
  var Server := Listener.Accept(10000);
  Poll.Remove(Listener);
  Poll.Add(Server, [TPollEvent.Read], 2);
  Show('no data', Poll.Wait(0));
  Client.WriteText('hello');
  Show('data', Poll.Wait(10000));
  var Buffer: TBytes;
  SetLength(Buffer, 64);
  WriteLn('read: ', Server.Read(Buffer, 0, Length(Buffer)));
  Show('drained', Poll.Wait(20));

  var Udp := TUdpSocket.Bind(TIPEndPoint.Parse('127.0.0.1:0'));
  Poll.Add(Udp, [TPollEvent.Read], 3);
  Udp.SendTo([7], Udp.LocalEndPoint);
  Show('datagram', Poll.Wait(10000));
  Poll.Remove(Udp);

  var Reader: TPipeReader;
  var Writer: TPipeWriter;
  TPipe.Create(Reader, Writer);
  try
    Poll.Add(Reader, [TPollEvent.Read], 4);
  except
    on E: ENotSupportedException do
      WriteLn(E.Message);
  end;

  var Closer := TTask.Future(
    procedure
    begin
      Sleep(50);
      Server.Close;
    end);
  // A limit: should the task fail (its Sleep raises when the standard output it flushes is a
  // broken pipe), the program still ends instead of waiting for it forever.
  Show('closed while waiting', Poll.Wait(10000));
  Closer.Wait;
  WriteLn('count: ', Poll.Count);
end.
