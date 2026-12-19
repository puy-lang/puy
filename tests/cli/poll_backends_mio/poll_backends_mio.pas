program PollBackendsMio;

// With the poll backend for the runtime, a TPoll that names the OS's own backend (epoll on
// Linux, kqueue on macOS) waits with sets of its own: a listener, a connection with data, more
// data after a read that took everything, the end of a pipe and a handle closed during a Wait.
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

function NativePoll: TPoll;
begin
  try
    Result := TPoll.Create(TIOBackend.Epoll);
  except
    on ENotSupportedException do
      Result := TPoll.Create(TIOBackend.Kqueue);
  end;
end;

begin
  WriteLn('runtime: ', TCapabilities.IOBackend);
  var Poll := NativePoll;
  WriteLn('backend is native: ', (Poll.Backend = TIOBackend.Epoll) or
    (Poll.Backend = TIOBackend.Kqueue));

  var Listener := TTcpListener.Listen(TIPEndPoint.Parse('127.0.0.1:0'));
  Poll.Add(Listener, [TPollEvent.Read], 1);
  Show('idle', Poll.Wait(20));
  var Client := TTcpClient.Connect(Listener.LocalEndPoint, 10000);
  Show('connecting', Poll.Wait(10000));
  var Server := Listener.Accept(10000);
  Poll.Remove(Listener);
  Poll.Add(Server, [TPollEvent.Read], 2);
  Client.WriteText('hello');
  Show('data', Poll.Wait(10000));
  var Buffer: TBytes;
  SetLength(Buffer, 64);
  WriteLn('read: ', Server.Read(Buffer, 0, Length(Buffer)));
  Show('drained', Poll.Wait(20));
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
  Poll.Remove(Server);

  var Reader: TPipeReader;
  var Writer: TPipeWriter;
  TPipe.Create(Reader, Writer);
  Poll.Add(Reader, [TPollEvent.Read], 3);
  Show('empty pipe', Poll.Wait(20));
  Writer.Close;
  Show('end', Poll.Wait(10000));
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
end.
