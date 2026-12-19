// puy-test: test-net, clock=0, random=12345
program WebSocketAuthorize;

// TWebSocketAcceptOptions.Authorize on THttpServer and on a TWebSocketListener over loopback TCP:
// the identity it gives (TWebSocket.Identity), the 401 of a refusal without calling the
// procedure, the 500 reported to OnError for a failing Authorize, a canceled Authorize that
// ends the connection without an answer, the Origin checked first, and the end points of the
// request the listener makes.
uses
  System.SysUtils, Puy.IO, Puy.Net.Sockets, Puy.Net.Http, Puy.Net.HttpClient, Puy.Net.HttpServer,
  Puy.Net.Transport, Puy.Net.WebSocket, Puy.Tasks;

var
  Calls: Integer;

function Authorize(const Request: THttpServerRequest; var Identity: string): Boolean;
begin
  Inc(Calls);
  var Token := Request.BearerToken;
  if Token = '' then
    Token := Request.Cookie('session');
  if Token = 'boom' then
    raise EInvalidOperation.Create('the store of sessions is down');
  if Token = 'cancel' then
    raise ECanceledError.Create('the task was canceled');
  Result := Token = 'good';
  if Result then
    Identity := 'alice';
end;

function Handle(const Request: THttpServerRequest): THttpServerResponse;
begin
  var Options := TWebSocketAcceptOptions.Default;
  if Request.Path = '/chat' then
    Options.Authorize := Authorize;
  Result := TWebSocket.Accept(Request, Options,
    procedure(Ws: TWebSocket)
    begin
      Ws.SendText('hello [' + Ws.Identity + ']');
    end);
end;

function ClientOptions(const Name, Value, Origin: string): TWebSocketClientOptions;
begin
  Result := TWebSocketClientOptions.Default;
  Result.Proxy := TProxySettings.None;
  Result.Origin := Origin;
  Result.Headers := THttpHeaders.Create;
  if Name <> '' then
    Result.Headers.Add(Name, Value);
end;

procedure TryConnect(const Url: string; const Options: TWebSocketClientOptions);
begin
  Calls := 0;
  try
    var Ws := TWebSocket.Connect(Url, Options);
    WriteLn('  ', Ws.Receive.Text, ', client identity [', Ws.Identity, ']');
    Ws.Close;
  except
    on E: EWebSocketHandshakeError do
      WriteLn('  ', E.ClassName, ' ', E.StatusCode, ': ', E.Message);
  end;
  WriteLn('  calls: ', Calls);
end;

begin
  var Server := THttpServer.Create(Handle);
  Server.Listen(TIPEndPoint.Parse('127.0.0.1:0'));
  Server.OnError :=
    procedure(Request: THttpServerRequest; E: Exception)
    begin
      WriteLn('  OnError: ', Request.Path, ': ', E.ClassName, ': ', E.Message);
    end;
  var Base := 'ws://' + Server.LocalEndPoints[0].ToString;
  var Running := TTask.Future(
    procedure
    begin
      Server.Run;
    end);

  WriteLn('-- Accept: let in');
  TryConnect(Base + '/chat', ClientOptions('Authorization', 'Bearer good', ''));
  TryConnect(Base + '/chat', ClientOptions('Cookie', 'theme=dark; session=good', ''));
  WriteLn('-- Accept: no Authorize');
  TryConnect(Base + '/open', ClientOptions('', '', ''));
  WriteLn('-- Accept: refused with 401');
  TryConnect(Base + '/chat', ClientOptions('Authorization', 'Bearer bad', ''));
  TryConnect(Base + '/chat', ClientOptions('', '', ''));
  WriteLn('-- Accept: Authorize fails (500, reported)');
  TryConnect(Base + '/chat', ClientOptions('Authorization', 'Bearer boom', ''));
  WriteLn('-- Accept: Authorize canceled (no answer, not reported)');
  TryConnect(Base + '/chat', ClientOptions('Authorization', 'Bearer cancel', ''));
  WriteLn('-- Accept: the Origin first');
  TryConnect(Base + '/chat', ClientOptions('Authorization', 'Bearer good', 'https://evil.test'));
  Server.Shutdown;
  Running.Wait;

  WriteLn('-- TWebSocketListener over TCP');
  var Options := TWebSocketAcceptOptions.Default;
  Options.Authorize :=
    function(const Request: THttpServerRequest; var Identity: string): Boolean
    begin
      WriteLn('  Authorize: remote ', Request.RemoteEndPoint.Address.ToString, ', local ',
        Request.LocalEndPoint.Address.ToString, ', tls ', Request.IsTls);
      Identity := Request.BearerToken;
      Result := Identity <> '';
    end;
  var Listener: IStreamListener := TWebSocketListener.Create(
    TTransport.Listen('tcp://127.0.0.1:0'), '/jobs', Options);
  var Accepting := TTask.Future<string>(
    function: string
    begin
      var Stream := Listener.AcceptStream;
      var Buffer: TBytes;
      SetLength(Buffer, 1);
      Stream.Read(Buffer, 0, 1);
      Result := TWebSocketStream(Stream).Socket.Identity;
      Stream.Close;
    end);
  var Ws := TWebSocket.Connect('ws://' + Copy(Listener.Address, 6, MaxInt),
    ClientOptions('Authorization', 'Bearer bob', ''));
  Ws.SendBinary([1]);
  WriteLn('  identity: ', Accepting.Value);
  Ws.Close;
  Listener.Close;
end.
