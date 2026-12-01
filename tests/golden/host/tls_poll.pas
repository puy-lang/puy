// puy-test: native-only, tls, test-ext, test-net=native
// A TTlsStream in a TPoll: decrypted plaintext left from a partial Read is ready without
// waiting for the socket, nothing to read waits until the deadline, and closing only the TLS
// side (OwnsInner = False) returns the stream as closed once and then drops it.
program TlsPoll;

uses System.SysUtils, System.Classes, Puy.IO, Puy.IO.Poll, Puy.Net.Sockets, Puy.Net.Tls,
  Puy.Tasks, TestExt.Tls;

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

function ReadText(Stream: TStream; Count: Integer): string;
begin
  var Buffer: TBytes;
  SetLength(Buffer, Count);
  Result := TEncoding.UTF8.GetString(Buffer, 0, Stream.Read(Buffer, Count));
end;

begin
  var Options := Default(TTlsServerOptions);
  Options.CertificatePem := TlsTestCertificatePem('server');
  Options.PrivateKeyPem := TlsTestPrivateKeyPem('server');
  var Listener := TTcpListener.Listen(TIPEndPoint.Parse('127.0.0.1:0'));
  // Sends the plaintext in two parts: the second after a byte from the client.
  var Server := TTask.Future<string>(
    function: string
    begin
      var Tls := TTlsStream.CreateServer(Listener.Accept(5000), Options);
      Tls.ReadTimeout := 5000;
      Tls.WriteTimeout := 5000;
      Tls.WriteText('hello');
      Result := ReadText(Tls, 1);
      Tls.WriteText('world');
      // The client closes only its TLS side: this reads its close_notify.
      Result := Result + ' ' + IntToStr(Length(ReadText(Tls, 5)));
      Tls.Close;
    end);

  var Tcp := TTcpClient.Connect(Listener.LocalEndPoint, 5000);
  var ClientOptions := Default(TTlsClientOptions);
  ClientOptions.ServerName := 'localhost';
  var Client := TTlsStream.Create(Tcp, ClientOptions, False);
  Client.ReadTimeout := 5000;
  var Poll := TPoll.Create;
  Poll.Add(Client, [TPollEvent.Read], 1);

  // (1) A partial Read leaves plaintext that the socket no longer shows.
  WriteLn('first: ', ReadText(Client, 2));
  Show('left in the session', Poll.Wait(5000));
  WriteLn('rest: ', ReadText(Client, 10));

  // (2) Nothing has arrived: the deadline passes.
  Show('nothing yet', Poll.Wait(50));
  Client.WriteText('g');
  Show('second part', Poll.Wait(5000));
  WriteLn('second: ', ReadText(Client, 10));

  // (3) Closing the TLS side during a Wait returns the stream with its events. The server
  // then closes, which makes the open transport readable, but the stream is not returned
  // again: it left the poll.
  var Closer := TTask.Future(
    procedure
    begin
      Sleep(20);
      Client.Close;
    end);
  Show('closed while waiting', Poll.Wait(5000));
  Closer.Wait;
  WriteLn('server: ', Server.Value);
  var Transport := TPoll.Create;
  Transport.Add(Tcp, [TPollEvent.Read], 9);
  Show('transport', Transport.Wait(5000));
  Show('after the close', Poll.Wait(50));
  WriteLn('count: ', Poll.Count);
  Tcp.Close;
  Listener.Close;
end.
