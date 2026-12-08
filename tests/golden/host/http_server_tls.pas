// puy-test: native-only, tls, test-ext, test-net=native, random=12345
// ListenTls serves HTTPS next to a plain listener: ALPN offers only http/1.1, requests over TLS
// have IsTls, a connection carries several requests, a failed handshake closes the connection
// without a report, and ServeConnection serves a TTlsStream the caller made.
program HttpServerTls;

uses
  System.SysUtils, System.Classes, Puy.Net.Sockets, Puy.Net.Tls, Puy.Net.Http,
  Puy.Net.HttpServer, Puy.Tasks, TestExt.Tls;

function Exchange(const Connection: TStream; const Request: string): string;
begin
  var Bytes := TEncoding.UTF8.GetBytes(Request);
  Connection.WriteBuffer(Bytes, Length(Bytes));
  var Reader := THttpReader.Create(Connection, THttpLimits.ClientDefault);
  var Head := Reader.ReadResponseHead;
  var Body := Reader.OpenResponseBody(Head, 'GET');
  SetLength(Bytes, 0);
  SetLength(Bytes, 200);
  var N := Body.Read(Bytes, 0, Length(Bytes));
  Result := IntToStr(Head.StatusCode) + ' [' + Head.Headers.Value('Connection') + '] ' +
    TEncoding.UTF8.GetString(Bytes, 0, N);
end;

function ServerOptions: TTlsServerOptions;
begin
  Result := Default(TTlsServerOptions);
  Result.CertificatePem := TlsTestCertificatePem('server');
  Result.PrivateKeyPem := TlsTestPrivateKeyPem('server');
end;

begin
  var Server := THttpServer.Create(
    function(const Request: THttpServerRequest): THttpServerResponse
    begin
      Result := THttpServerResponse.Text(Request.Path + ' tls=' + BoolToStr(Request.IsTls, True) +
        ' local=' + Request.LocalEndPoint.Address.ToString);
    end);
  var Errors := 0;
  Server.OnError :=
    procedure(Request: THttpServerRequest; E: Exception)
    begin
      Inc(Errors);
    end;
  Server.ListenTls(TIPEndPoint.Parse('127.0.0.1:0'), ServerOptions);
  Server.Listen(TIPEndPoint.Parse('127.0.0.1:0'));
  var Tls := Server.LocalEndPoints[0];
  var Plain := Server.LocalEndPoints[1];
  var Running := TTask.Future(
    procedure
    begin
      Server.Run;
    end);

  // Two requests on one TLS connection; the client offers h2 too, and the server picks http/1.1.
  var Options := Default(TTlsClientOptions);
  Options.Alpn := ['h2', 'http/1.1'];
  var Client := TTlsStream.Connect('localhost', Tls.Port, Options, 5000);
  Client.ReadTimeout := 5000;
  Client.WriteTimeout := 5000;
  WriteLn(Exchange(Client, 'GET /one HTTP/1.1'#13#10'Host: a'#13#10#13#10));
  WriteLn('ALPN: ', Client.NegotiatedAlpn);
  WriteLn(Exchange(Client, 'GET /two HTTP/1.1'#13#10'Host: a'#13#10'Connection: close'#13#10#13#10));
  var Rest: TBytes;
  SetLength(Rest, 1);
  WriteLn('closed: ', Client.Read(Rest, 1));
  Client.Close;

  // A client that offers no ALPN still gets HTTP/1.1.
  Client := TTlsStream.Connect('localhost', Tls.Port, 5000);
  Client.ReadTimeout := 5000;
  WriteLn(Exchange(Client, 'GET /three HTTP/1.0'#13#10#13#10));
  WriteLn('ALPN: [', Client.NegotiatedAlpn, ']');
  Client.Close;

  // The plain listener of the same server.
  var PlainClient := TTcpClient.Connect(Plain);
  PlainClient.ReadTimeout := 5000;
  WriteLn(Exchange(PlainClient, 'GET /plain HTTP/1.1'#13#10'Host: a'#13#10'Connection: close'#13#10#13#10));
  PlainClient.Close;

  // Plain HTTP to the TLS listener fails the handshake: the server closes without an answer.
  var Wrong := TTcpClient.Connect(Tls);
  Wrong.ReadTimeout := 5000;
  Wrong.WriteText('GET / HTTP/1.1'#13#10'Host: a'#13#10#13#10);
  var Answer: TBytes;
  SetLength(Answer, 100);
  var Total := 0;
  var Got := 0;
  repeat
    Got := Wrong.Read(Answer, 0, Length(Answer));
    Inc(Total, Got);
  until Got = 0;
  // At most a TLS alert record (content type 21), never an HTTP answer.
  Write('plain HTTP to the TLS port: ', Total, ' bytes');
  if Total > 0 then
    Write(', first byte ', Answer[0]);
  WriteLn;
  Wrong.Close;

  // A client that offers only h2 fails the handshake.
  Options.Alpn := ['h2'];
  Client := TTlsStream.Connect('localhost', Tls.Port, Options, 5000);
  Client.ReadTimeout := 5000;
  try
    Client.Handshake;
    WriteLn('h2 only: handshake completed');
  except
    on E: ETlsError do
      WriteLn('h2 only: ', E.Reason, ' ', E.Message);
  end;
  Client.Close;

  Running.Cancel;
  try
    Running.Wait;
  except
    on E: ECanceledError do
      WriteLn('Run: ', E.ClassName);
  end;
  WriteLn('errors reported: ', Errors);

  // ServeConnection serves a TTlsStream made by the caller.
  var Listener := TTcpListener.Listen(TIPEndPoint.Parse('127.0.0.1:0'));
  var Serving := TTask.Future(
    procedure
    begin
      var Accepted := Listener.Accept(5000);
      Server.ServeConnection(TTlsStream.CreateServer(Accepted, ServerOptions), Accepted.RemoteEndPoint);
    end);
  Client := TTlsStream.Connect('localhost', Listener.LocalEndPoint.Port, 5000);
  Client.ReadTimeout := 5000;
  WriteLn(Exchange(Client, 'GET /own HTTP/1.1'#13#10'Host: a'#13#10'Connection: close'#13#10#13#10));
  Client.Close;
  Serving.Wait;
  Listener.Close;
end.
