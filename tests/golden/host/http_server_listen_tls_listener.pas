// puy-test: native-only, tls, test-ext, test-net=native, random=12345
// THttpServer.Listen with a TTlsListener serves HTTPS: requests have IsTls and the default end
// points, a failed handshake closes only its connection, and the server does not look at ALPN:
// it speaks HTTP/1.1 even after h2 was chosen.
program HttpServerListenTlsListener;

uses
  System.SysUtils, System.Classes, Puy.IO, Puy.Net.Sockets, Puy.Net.Tls, Puy.Net.Http,
  Puy.Net.HttpServer, Puy.Tasks, TestExt.Tls;

type
  // Keeps the last stream of the inner listener, and may give it a WriteTimeout first.
  TKeepingListener = class(TRefObject, IStreamListener)
  private
    FInner: IStreamListener;
    FLast: TIOStream;
    FWriteTimeout: Integer;
  public
    constructor Create(const Inner: IStreamListener);
    function AcceptStream(Timeout: Integer = -1): TIOStream;
    procedure Close;
    function Address: string;
    property Last: TIOStream read FLast;
    property WriteTimeout: Integer read FWriteTimeout write FWriteTimeout;
  end;

constructor TKeepingListener.Create(const Inner: IStreamListener);
begin
  inherited Create;
  FInner := Inner;
  FWriteTimeout := -1;
end;

function TKeepingListener.AcceptStream(Timeout: Integer): TIOStream;
begin
  FLast := FInner.AcceptStream(Timeout);
  FLast.WriteTimeout := FWriteTimeout;
  Result := FLast;
end;

procedure TKeepingListener.Close;
begin
  FInner.Close;
end;

function TKeepingListener.Address: string;
begin
  Result := FInner.Address;
end;

function Exchange(const Connection: TStream; const Request: string): string;
begin
  var Bytes := TEncoding.UTF8.GetBytes(Request);
  Connection.WriteBuffer(Bytes, Length(Bytes));
  var Reader := THttpReader.Create(Connection, THttpLimits.ClientDefault);
  var Head := Reader.ReadResponseHead;
  var Body := Reader.OpenResponseBody(Head, 'GET');
  SetLength(Bytes, 200);
  var N := Body.Read(Bytes, 0, Length(Bytes));
  Result := IntToStr(Head.StatusCode) + ' ' + TEncoding.UTF8.GetString(Bytes, 0, N);
end;

begin
  var Keeping: TKeepingListener := nil;
  var Server := THttpServer.Create(
    function(const Request: THttpServerRequest): THttpServerResponse
    begin
      if Request.Path = '/timeout' then
        Exit(THttpServerResponse.Text('WriteTimeout ' + IntToStr(Keeping.Last.WriteTimeout)));
      Result := THttpServerResponse.Text(Request.Path + ' tls=' + BoolToStr(Request.IsTls, True) +
        ' remote=' + Request.RemoteEndPoint.ToString + ' local=' + Request.LocalEndPoint.ToString);
    end);
  var Errors := 0;
  Server.OnError :=
    procedure(Request: THttpServerRequest; E: Exception)
    begin
      Inc(Errors);
    end;
  var Options := Default(TTlsServerOptions);
  Options.CertificatePem := TlsTestCertificatePem('server');
  Options.PrivateKeyPem := TlsTestPrivateKeyPem('server');
  Options.Alpn := ['h2', 'http/1.1'];
  var Tcp := TTcpListener.Listen(TIPEndPoint.Parse('127.0.0.1:0'));
  var Port := Tcp.LocalEndPoint.Port;
  Keeping := TKeepingListener.Create(TTlsListener.Create(Tcp, Options));
  Server.Listen(Keeping);
  WriteLn('end point: ', Server.LocalEndPoints[0].ToString);
  var Running := TTask.Future(
    procedure
    begin
      Server.Run;
    end);

  // Plain HTTP fails the handshake: the connection closes without an HTTP answer.
  var Wrong := TTcpClient.Connect(TIPEndPoint.Parse('127.0.0.1:' + IntToStr(Port)));
  Wrong.ReadTimeout := 5000;
  Wrong.WriteText('GET / HTTP/1.1'#13#10'Host: a'#13#10#13#10);
  var Bytes: TBytes;
  SetLength(Bytes, 100);
  var N := Wrong.Read(Bytes, 0, Length(Bytes));
  WriteLn('plain HTTP: ', (N = 0) or (Bytes[0] = 21));
  Wrong.Close;

  var ClientOptions := Default(TTlsClientOptions);
  for var Protocol in ['http/1.1', 'h2'] do
  begin
    ClientOptions.Alpn := [Protocol];
    var Client := TTlsStream.Connect('localhost', Port, ClientOptions, 5000);
    Client.ReadTimeout := 5000;
    Client.WriteTimeout := 5000;
    WriteLn(Exchange(Client, 'GET /one HTTP/1.1'#13#10'Host: a'#13#10#13#10));
    WriteLn('ALPN: ', Client.NegotiatedAlpn);
    WriteLn(Exchange(Client,
      'GET /two HTTP/1.1'#13#10'Host: a'#13#10'Connection: close'#13#10#13#10));
    WriteLn('closed: ', Client.Read(Bytes, 1));
    Client.Close;
  end;

  // The stream gets the WriteTimeout of the server, unless it has one.
  for var WriteTimeout in [-1, 1234] do
  begin
    Keeping.WriteTimeout := WriteTimeout;
    // The acceptor already waits with the old value: this connection takes that wait
    TTlsStream.Connect('localhost', Port, 5000).Close;
    var Client := TTlsStream.Connect('localhost', Port, 5000);
    Client.ReadTimeout := 5000;
    WriteLn(Exchange(Client,
      'GET /timeout HTTP/1.1'#13#10'Host: a'#13#10'Connection: close'#13#10#13#10));
    Client.Close;
  end;

  // The preface of HTTP/2 is a request the server refuses.
  var Http2 := TTlsStream.Connect('localhost', Port, ClientOptions, 5000);
  Http2.ReadTimeout := 5000;
  WriteLn(Exchange(Http2, 'PRI * HTTP/2.0'#13#10#13#10'SM'#13#10#13#10));
  Http2.Close;

  Server.Shutdown;
  Running.Wait;
  WriteLn('errors reported: ', Errors);
  try
    Tcp.Accept;
  except
    on E: EInOutError do WriteLn('after Run: ', E.Message);
  end;
end.
