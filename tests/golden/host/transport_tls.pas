// puy-test: native-only, tls, test-ext, test-net=native, random=12345
// tls:// completes the handshake inside Dial, under the one timeout of the whole layer, and
// TTlsListener returns the server stream before its handshake. wss:// puts a WebSocket over the
// TLS layer, and TWebSocketListener over TTlsListener serves it.
program TransportTls;

uses
  System.SysUtils, System.Classes, Puy.IO, Puy.Net.Sockets, Puy.Net.Tls, Puy.Net.Transport,
  Puy.Net.WebSocket, Puy.Tasks, TestExt.Tls;

function ReadText(Stream: TIOStream; Count: Integer): string;
begin
  var Buffer: TBytes;
  SetLength(Buffer, Count);
  Stream.ReadBuffer(Buffer, Count);
  Result := TEncoding.UTF8.GetString(Buffer);
end;

procedure WriteText(Stream: TIOStream; const Text: string);
begin
  var Bytes := TEncoding.UTF8.GetBytes(Text);
  Stream.WriteBuffer(Bytes, Length(Bytes));
end;

function Masked(const Address: string; Port: Integer): string;
begin
  Result := StringReplace(Address, ':' + IntToStr(Port), ':<port>', []);
end;

begin
  // The stream Dial returns has finished its handshake.
  var Port := StartTlsServer('echo');
  var Tls := TTransport.Dial('tls://localhost:' + IntToStr(Port), 5000) as TTlsStream;
  WriteLn(Tls.ClassName, ' ', Tls.ProtocolVersion);
  WriteText(Tls, 'hello');
  WriteLn(ReadText(Tls, 5));
  Tls.Close;

  // A server that never answers the handshake runs out the timeout of Dial.
  Port := StartTlsServer('silent');
  try
    TTransport.Dial('tls://localhost:' + IntToStr(Port), 200);
  except
    on E: ETimeoutError do WriteLn(E.ClassName, ': ', E.Message);
  end;

  // A failed verification is raised by Dial itself.
  Port := StartTlsServer('wrong-name');
  try
    TTransport.Dial('tls://localhost:' + IntToStr(Port), 5000);
  except
    on E: ETlsError do WriteLn(E.Reason, ': ', E.Message);
  end;

  // The options give a server name other than the host of the address.
  Port := StartTlsServer('echo');
  var Options := Default(TTransportOptions);
  Options.Tls.ServerName := 'localhost';
  var Dialer := TTransport.Dialer('tls://127.0.0.1:' + IntToStr(Port), Options);
  WriteLn(Masked(Dialer.Address, Port));
  Tls := Dialer.Dial(5000) as TTlsStream;
  WriteText(Tls, 'again');
  WriteLn(ReadText(Tls, 5));
  Tls.Close;
  WriteLn(TTlsDialer.Create(TUnixDialer.Create('/run/a.sock'), Options.Tls).Address);

  // TTlsListener wraps any listener; AcceptStream does not wait for the handshake.
  var ServerOptions := Default(TTlsServerOptions);
  ServerOptions.CertificatePem := TlsTestCertificatePem('server');
  ServerOptions.PrivateKeyPem := TlsTestPrivateKeyPem('server');
  var Inner := TTcpListener.Listen(TIPEndPoint.Parse('127.0.0.1:0'));
  Port := Inner.LocalEndPoint.Port;
  var Listener: IStreamListener := TTlsListener.Create(Inner, ServerOptions);
  WriteLn(Masked(Listener.Address, Port));
  var Plain := TTransport.Dial('tcp://127.0.0.1:' + IntToStr(Port), 5000);
  var Quiet := Listener.AcceptStream(5000);
  WriteLn('accepted before the handshake: ', Quiet.ClassName);
  Quiet.Close;
  Plain.Close;

  var Server := TTask.Future<string>(
    function: string
    begin
      var Stream := Listener.AcceptStream(5000);
      Stream.ReadTimeout := 5000;
      Result := ReadText(Stream, 4);
      WriteText(Stream, 'pong');
      Stream.Close;
    end
  );
  var Client := TTransport.Dial('tls://localhost:' + IntToStr(Port), 5000);
  WriteText(Client, 'ping');
  WriteLn(ReadText(Client, 4), ' ', Server.Value);
  Client.Close;
  Listener.Close;
  try
    Listener.AcceptStream(0);
  except
    on E: EInOutError do WriteLn(E.ClassName, ': ', E.Message);
  end;

  // wss://: a WebSocket over TLS (ALPN http/1.1), served by TWebSocketListener over TTlsListener.
  Inner := TTcpListener.Listen(TIPEndPoint.Parse('127.0.0.1:0'));
  Port := Inner.LocalEndPoint.Port;
  Listener := TWebSocketListener.Create(TTlsListener.Create(Inner, ServerOptions), '/secure');
  WriteLn(Masked(Listener.Address, Port));
  Server := TTask.Future<string>(
    function: string
    begin
      var Stream := Listener.AcceptStream(5000);
      Stream.ReadTimeout := 5000;
      Result := ReadText(Stream, 4);
      WriteText(Stream, 'pong');
      Stream.Close;
    end
  );
  Client := TTransport.Dial('wss://localhost:' + IntToStr(Port) + '/secure', 5000);
  WriteText(Client, 'ping');
  WriteLn(ReadText(Client, 4), ' ', Server.Value, ' ', Client.ClassName);
  Client.Close;
  Listener.Close;

  // The options a TLS server stream refuses are reported when the listener is made.
  try
    TTlsListener.Create(TTransport.Listen('tcp://127.0.0.1:0'), Default(TTlsServerOptions));
  except
    on E: Exception do WriteLn(E.ClassName, ': ', E.Message);
  end;
end.
