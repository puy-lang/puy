// puy-test: native-only, tls, test-ext, test-net=native, random=12345
program HttpClientDialerHttps;

// HTTPS adds TLS to the stream from the dialer. The URL host supplies the server name unless
// TlsOptions overrides it, and the connection timeout also covers the handshake.
uses
  System.SysUtils, Puy.Net.Http, Puy.Net.HttpClient, Puy.Net.HttpServer, Puy.Net.Sockets,
  Puy.Net.Tls, Puy.Tasks, TestExt.Tls;

begin
  var Options := Default(TTlsServerOptions);
  Options.CertificatePem := TlsTestCertificatePem('server');
  Options.PrivateKeyPem := TlsTestPrivateKeyPem('server');
  var Server := THttpServer.Create(
    function(const Request: THttpServerRequest): THttpServerResponse
    begin
      Result := THttpServerResponse.Text(Request.Path + ' Host=' + Request.Headers.Value('Host') +
        ' tls=' + BoolToStr(Request.IsTls, True));
    end);
  Server.ListenTls(TIPEndPoint.Parse('127.0.0.1:0'), Options);
  var Running := TTask.Future(procedure begin Server.Run; end);

  var Client := THTTPClient.Create;
  Client.ConnectionTimeout := 5000;
  Client.ResponseTimeout := 5000;
  Client.ProxySettings := TProxySettings.Create('socks5://unused.test:1080');
  Client.Dialer := TTcpDialer.Create('127.0.0.1', Server.LocalEndPoints[0].Port);
  WriteLn(Client.Get('https://localhost/secure').ContentAsString);
  try
    Client.Get('https://invalid.test/');
  except
    on E: ETlsError do
      WriteLn(E.ClassName, ': ', E.Reason);
  end;
  var Tls := Default(TTlsClientOptions);
  Tls.ServerName := 'localhost';
  Client.TlsOptions := Tls;
  WriteLn(Client.Get('https://invalid.test:8443/override').ContentAsString);

  var Silent := TTcpListener.Listen(TIPEndPoint.Parse('127.0.0.1:0'));
  var Holding := TTask.Future<TTcpClient>(
    function: TTcpClient
    begin
      Result := Silent.Accept(5000);
    end);
  Client.Dialer := TTcpDialer.Create('127.0.0.1', Silent.LocalEndPoint.Port);
  Client.ConnectionTimeout := 300;
  try
    Client.Get('https://localhost/');
  except
    on E: ETimeoutError do
      WriteLn(E.ClassName);
  end;
  Holding.Value.Close;
  Silent.Close;
  Server.Shutdown;
  Running.Wait;
end.
