// puy-test: native-only, tls, test-ext, test-net=native, random=12345
program WebSocketConnectTls;

// TWebSocket.Connect with wss:// puts TLS under the handshake: the name of the URL host (or
// TWebSocketClientOptions.Tls.ServerName) is verified, ALPN offers http/1.1, the Host header
// leaves out the default port 443, and through an http:// proxy TLS runs inside the CONNECT
// tunnel. A certificate that does not name the expected server fails with ETlsError.
uses
  System.SysUtils, System.Classes, System.StrUtils, System.Hash, System.NetEncoding, Puy.IO, Puy.Net.Sockets,
  Puy.Net.Tls, Puy.Net.Http, Puy.Net.HttpClient, Puy.Net.WebSocket, Puy.Tasks, TestExt.Tls;

var
  TlsPort: Integer;

// Copies From to Into until From ends, then closes Into.
procedure Pump(const From, Into: TTcpClient);
begin
  var Buffer: TBytes;
  SetLength(Buffer, 16384);
  try
    var N := From.Read(Buffer, 0, Length(Buffer));
    while N > 0 do
    begin
      Into.WriteBuffer(Buffer, N);
      N := From.Read(Buffer, 0, Length(Buffer));
    end;
  except
    on Exception do
    begin
    end;
  end;
  Into.Close;
end;

// One proxy connection: answers CONNECT and joins it to the TLS server.
function ServeProxy(const Listener: TTcpListener): ITask;
begin
  Result := TTask.Future(
    procedure
    begin
      var Connection := Listener.Accept;
      var Head := THttpReader.Create(Connection, THttpLimits.ServerDefault).ReadRequestHead;
      WriteLn('proxy: ', Head.Method, ' ', Head.Target);
      var Upstream := TTcpClient.Connect('127.0.0.1', TlsPort);
      Connection.WriteText('HTTP/1.1 200 Connection established'#13#10#13#10);
      var Back := TTask.Future(
        procedure
        begin
          Pump(Upstream, Connection);
        end);
      Pump(Connection, Upstream);
      Back.Wait;
    end);
end;

// One WebSocket over TLS: prints the request, accepts it and echoes until the client closes.
function ServeWebSocket(const Listener: IStreamListener): ITask;
begin
  Result := TTask.Future(
    procedure
    begin
      var Stream := Listener.AcceptStream(5000);
      try
        var Request := THttpReader.Create(Stream, THttpLimits.ServerDefault).ReadRequestHead;
        WriteLn('server: ', Request.Target, ' Host=', Request.Headers.Value('Host').Replace(IntToStr(TlsPort), '<port>'),
          ' alpn=', (Stream as TTlsStream).NegotiatedAlpn);
        var Accept := TNetEncoding.Base64.EncodeBytesToString(
          THashSHA1.GetHashBytes(Request.Headers.Value('Sec-WebSocket-Key') + '258EAFA5-E914-47DA-95CA-C5AB0DC85B11'));
        var Answer := TEncoding.UTF8.GetBytes('HTTP/1.1 101 Switching Protocols'#13#10'Upgrade: websocket'#13#10 +
          'Connection: Upgrade'#13#10'Sec-WebSocket-Accept: ' + Accept + #13#10#13#10);
        Stream.WriteBuffer(Answer, Length(Answer));
        var Ws := TWebSocket.CreateServer(Stream);
        for var Msg in Ws do
          Ws.SendText('echo ' + Msg.Text);
      except
        // The client that refuses the certificate drops the connection.
        on ETlsError do
        begin
        end;
      end;
    end);
end;

procedure Roundtrip(const Listener: IStreamListener; const Url: string; const Options: TWebSocketClientOptions);
begin
  var Server := ServeWebSocket(Listener);
  var Ws := TWebSocket.Connect(Url, Options);
  Ws.SendText('over TLS');
  WriteLn('client: ', Ws.Receive.Text);
  Ws.Close;
  Server.Wait;
end;

begin
  var ServerOptions := Default(TTlsServerOptions);
  ServerOptions.CertificatePem := TlsTestCertificatePem('server');
  ServerOptions.PrivateKeyPem := TlsTestPrivateKeyPem('server');
  ServerOptions.Alpn := ['http/1.1'];
  var Inner := TTcpListener.Listen(TIPEndPoint.Parse('127.0.0.1:0'));
  TlsPort := Inner.LocalEndPoint.Port;
  var Listener: IStreamListener := TTlsListener.Create(Inner, ServerOptions);

  var Options := TWebSocketClientOptions.Default;
  Options.Proxy := TProxySettings.None;
  // The certificate of the test server names localhost.
  Roundtrip(Listener, 'wss://localhost:' + IntToStr(TlsPort) + '/direct', Options);

  WriteLn('through a proxy, with the name given in the options');
  var ProxyListener := TTcpListener.Listen(TIPEndPoint.Parse('127.0.0.1:0'));
  var Proxy := ServeProxy(ProxyListener);
  Options.Proxy.HttpsProxy := 'http://' + ProxyListener.LocalEndPoint.ToString;
  Options.Tls.ServerName := 'localhost';
  Roundtrip(Listener, 'wss://good.test/tunnel', Options);
  Proxy.Wait;
  ProxyListener.Close;

  WriteLn('a certificate that does not name the server');
  Options := TWebSocketClientOptions.Default;
  Options.Proxy := TProxySettings.None;
  Options.Tls.ServerName := 'other.test';
  var Server := ServeWebSocket(Listener);
  try
    TWebSocket.Connect('wss://localhost:' + IntToStr(TlsPort) + '/', Options).Close;
    WriteLn('client: connected');
  except
    on E: ETlsError do
      WriteLn('client: ', E.ClassName);
  end;
  Server.Wait;
  Listener.Close;
end.
