// puy-test: test-net, clock=0, random=12345
program WebSocketKeepAliveLoopback;

// The keepalive settings reach the WebSocket of TWebSocket.Accept (TWebSocketAcceptOptions) and
// of TWebSocket.Connect (TWebSocketClientOptions) over TCP: an end whose peer does not receive
// (and so sends no pong) gives up PingInterval + PongTimeout after it began to receive. The
// checks of the options apply to both.
uses
  System.SysUtils, Puy.Net.Sockets, Puy.Net.HttpClient, Puy.Net.HttpServer, Puy.Net.WebSocket,
  Puy.Tasks, Puy.Isolates;

var
  Events: TChannel<string>;
  Release: TChannel<Boolean>;

function Handle(const Request: THttpServerRequest): THttpServerResponse;
begin
  if Request.Path = '/pings' then
  begin
    var Options := TWebSocketAcceptOptions.Default;
    Options.WebSocket.PingInterval := 1000;
    Options.WebSocket.PongTimeout := 500;
    Exit(TWebSocket.Accept(Request, Options,
      procedure(Ws: TWebSocket)
      begin
        try
          Ws.Receive;
        except
          on E: EWebSocketError do
            Events.Send(Format('server: %s: %s (code %d)', [E.ClassName, E.Message, E.CloseCode]));
        end;
      end));
  end;
  if Request.Path = '/silent' then
    Exit(TWebSocket.Accept(Request,
      procedure(Ws: TWebSocket)
      begin
        // Does not receive, so the client's pings go unanswered
        Release.Receive;
      end));
  if Request.Path = '/check' then
  begin
    var Bad := TWebSocketAcceptOptions.Default;
    Bad.WebSocket.PongTimeout := -2;
    try
      TWebSocket.Accept(Request, Bad, procedure(Ws: TWebSocket) begin end);
    except
      on E: EArgumentOutOfRangeException do
        Exit(THttpServerResponse.Text(E.Message));
    end;
  end;
  Result := THttpServerResponse.Text('not found', 404);
end;

function ClientOptions(PingInterval: Integer): TWebSocketClientOptions;
begin
  Result := TWebSocketClientOptions.Default;
  Result.Proxy := TProxySettings.None;
  Result.WebSocket.PingInterval := PingInterval;
  Result.WebSocket.PongTimeout := 500;
end;

begin
  Events := TChannel<string>.Create(10);
  Release := TChannel<Boolean>.Create(1);
  var Server := THttpServer.Create(Handle);
  Server.Listen(TIPEndPoint.Parse('127.0.0.1:0'));
  var Base := 'ws://' + Server.LocalEndPoints[0].ToString;
  TTask.Future(
    procedure
    begin
      Server.Run;
    end);

  WriteLn('-- the server pings a client that does not receive');
  var Ws := TWebSocket.Connect(Base + '/pings', ClientOptions(0));
  WriteLn(Events.Receive);
  Ws.Close;

  WriteLn('-- the client pings a server that does not receive');
  Ws := TWebSocket.Connect(Base + '/silent', ClientOptions(1000));
  try
    Ws.Receive;
  except
    on E: EWebSocketError do
      WriteLn('client: ', E.ClassName, ': ', E.Message, ' (code ', E.CloseCode, ')');
  end;
  WriteLn('client CloseCode ', Ws.CloseCode);
  Release.Send(True);

  WriteLn('-- the options are checked');
  var Bad := ClientOptions(-1);
  try
    TWebSocket.Connect(Base + '/pings', Bad);
  except
    on E: EArgumentOutOfRangeException do
      WriteLn('Connect: ', E.Message);
  end;
  var Client := THTTPClient.Create;
  Client.ProxySettings := TProxySettings.None;
  WriteLn('Accept: ', Client.Get('http' + Copy(Base, 3, MaxInt) + '/check').ContentAsString);

  Server.Shutdown;
end.
