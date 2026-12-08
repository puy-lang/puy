// puy-test: native-only, tls, test-ext, test-net=native, random=12345
// ListenTls checks the TLS settings before it opens the listener: ALPN may hold only http/1.1,
// and the certificate and key must be usable. A handshake that does not finish within
// ReadHeaderTimeout closes the connection without an answer, the head after the handshake has a
// ReadHeaderTimeout of its own (408), a connection whose TLS settings no longer hold closes
// without stopping Run, and Shutdown closes a connection that is still in its handshake.
program HttpServerTlsErrors;

uses
  System.SysUtils, System.Classes, System.Diagnostics, Puy.Net.Sockets, Puy.Net.Tls,
  Puy.Net.Http, Puy.Net.HttpServer, Puy.Tasks, TestExt.Tls;

function ServerOptions: TTlsServerOptions;
begin
  Result := Default(TTlsServerOptions);
  Result.CertificatePem := TlsTestCertificatePem('server');
  Result.PrivateKeyPem := TlsTestPrivateKeyPem('server');
end;

procedure TryListen(const Server: THttpServer; const Name: string; const Options: TTlsServerOptions);
begin
  try
    Server.ListenTls(TIPEndPoint.Parse('127.0.0.1:0'), Options);
    WriteLn(Name, ': listening');
  except
    on E: Exception do
      WriteLn(Name, ': ', E.ClassName, ': ', E.Message);
  end;
end;

// Reads until the server closes; returns the number of bytes.
function ReadToEnd(const Client: TTcpClient): Integer;
begin
  var Buffer: TBytes;
  SetLength(Buffer, 100);
  Result := 0;
  var N := 0;
  repeat
    N := Client.Read(Buffer, 0, Length(Buffer));
    Inc(Result, N);
  until N = 0;
end;

begin
  var Server := THttpServer.Create(
    function(const Request: THttpServerRequest): THttpServerResponse
    begin
      Result := THttpServerResponse.Text('ok');
    end);

  var Options := ServerOptions;
  Options.Alpn := ['h2', 'http/1.1'];
  TryListen(Server, 'h2', Options);
  Options.Alpn := [''];
  TryListen(Server, 'empty name', Options);
  Options := ServerOptions;
  Options.CertificatePem := '';
  TryListen(Server, 'no certificate', Options);
  Options := ServerOptions;
  Options.PrivateKeyPem := TlsTestPrivateKeyPem('client');
  TryListen(Server, 'other key', Options);
  Options := ServerOptions;
  Options.ClientAuth := TTlsClientAuth.Required;
  TryListen(Server, 'no client trust', Options);
  WriteLn('listeners after the failures: ', Length(Server.LocalEndPoints));
  Options := ServerOptions;
  Options.Alpn := ['http/1.1'];
  TryListen(Server, 'http/1.1', Options);

  // A client that connects and never starts the handshake.
  var ServerOptionsShort := THttpServerOptions.Default;
  ServerOptionsShort.ReadHeaderTimeout := 300;
  ServerOptionsShort.HandleSignals := False;
  var Short := THttpServer.Create(
    function(const Request: THttpServerRequest): THttpServerResponse
    begin
      Result := THttpServerResponse.Text('ok');
    end, ServerOptionsShort);
  Short.ListenTls(TIPEndPoint.Parse('127.0.0.1:0'), ServerOptions);
  var Running := TTask.Future(
    procedure
    begin
      Short.Run;
    end);
  var Silent := TTcpClient.Connect(Short.LocalEndPoints[0]);
  Silent.ReadTimeout := 5000;
  var Clock := TStopwatch.StartNew;
  WriteLn('silent client: ', ReadToEnd(Silent), ' bytes, closed within the timeout: ',
    Clock.ElapsedMilliseconds < 4000);
  Silent.Close;
  // A client that completes the handshake and sends no request head gets 408.
  var Quiet := TTlsStream.Connect('localhost', Short.LocalEndPoints[0].Port, 5000);
  Quiet.ReadTimeout := 5000;
  Quiet.Handshake;
  var Reader := THttpReader.Create(Quiet, THttpLimits.ClientDefault);
  WriteLn('quiet TLS client: ', Reader.ReadResponseHead.StatusCode);
  Quiet.Close;
  try
    Short.ListenTls(TIPEndPoint.Parse('127.0.0.1:0'), ServerOptions);
  except
    on E: EInvalidOperation do
      WriteLn(E.Message);
  end;

  Short.Shutdown;
  Running.Wait;

  // The client trust is a shared reference: changing it after ListenTls so that the settings
  // no longer hold closes the next TLS connection, and Run serves the other listener still.
  Options := ServerOptions;
  Options.ClientAuth := TTlsClientAuth.Required;
  Options.ClientTrust := TTlsTrust.Create;
  Options.ClientTrust.AddCertificates(TlsTestRootPem('default'));
  var Changed := THttpServer.Create(
    function(const Request: THttpServerRequest): THttpServerResponse
    begin
      Result := THttpServerResponse.Text('ok');
    end, ServerOptionsShort);
  Changed.ListenTls(TIPEndPoint.Parse('127.0.0.1:0'), Options);
  Changed.Listen(TIPEndPoint.Parse('127.0.0.1:0'));
  Options.ClientTrust.ReplaceWithBundled;
  Running := TTask.Future(
    procedure
    begin
      Changed.Run;
    end);
  var Refused := TTcpClient.Connect(Changed.LocalEndPoints[0]);
  Refused.ReadTimeout := 5000;
  WriteLn('changed trust: ', ReadToEnd(Refused), ' bytes');
  Refused.Close;
  var PlainClient := TTcpClient.Connect(Changed.LocalEndPoints[1]);
  PlainClient.ReadTimeout := 5000;
  PlainClient.WriteText('GET / HTTP/1.1'#13#10'Host: a'#13#10'Connection: close'#13#10#13#10);
  Reader := THttpReader.Create(PlainClient, THttpLimits.ClientDefault);
  WriteLn('plain listener still serves: ', Reader.ReadResponseHead.StatusCode);
  PlainClient.Close;
  Changed.Shutdown;
  Running.Wait;

  // Shutdown closes a connection in its handshake at once, and Run returns. Neither the
  // handshake nor the shutdown has a deadline here, so only that ends the connection.
  var Patient := THttpServerOptions.Default;
  Patient.ReadHeaderTimeout := -1;
  Patient.ShutdownTimeout := -1;
  Patient.HandleSignals := False;
  var Server2 := THttpServer.Create(
    function(const Request: THttpServerRequest): THttpServerResponse
    begin
      Result := THttpServerResponse.Text('ok');
    end, Patient);
  Server2.ListenTls(TIPEndPoint.Parse('127.0.0.1:0'), ServerOptions);
  Running := TTask.Future(
    procedure
    begin
      Server2.Run;
    end);
  var Waiting := TTcpClient.Connect(Server2.LocalEndPoints[0]);
  Waiting.ReadTimeout := 5000;
  // Time for Run to accept the connection.
  Sleep(200);
  Server2.Shutdown;
  Running.Wait;
  WriteLn('Run returned; waiting client: ', ReadToEnd(Waiting), ' bytes');
  Waiting.Close;
end.
