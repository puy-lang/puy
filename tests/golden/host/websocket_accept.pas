// puy-test: test-net, clock=0, random=12345
program WebSocketAccept;

// TWebSocket.Accept upgrades a request of THttpServer to a WebSocket that TWebSocket.Connect
// talks to: messages both ways, the subprotocol chosen, the default Origin check and
// AllowedOrigins, the requests it refuses (400, 426), and the close codes when the procedure
// returns (1000) or fails (1011, reported to OnError).
uses
  System.SysUtils, Puy.Net.Sockets, Puy.Net.Http, Puy.Net.HttpClient, Puy.Net.HttpServer, Puy.Net.WebSocket,
  Puy.Tasks;

var
  Server: THttpServer;
  Base: string;

function Handle(const Request: THttpServerRequest): THttpServerResponse;
begin
  if Request.Path = '/echo' then
  begin
    var Options := TWebSocketAcceptOptions.Default;
    Options.Subprotocols := ['v2', 'v1'];
    Options.AllowedOrigins := ['https://app.test'];
    Exit(TWebSocket.Accept(Request, Options,
      procedure(Ws: TWebSocket)
      begin
        for var Msg in Ws do
          if Msg.IsText then
            Ws.SendText('echo ' + Msg.Text + ' via ' + Ws.Subprotocol)
          else
            Ws.SendBinary(Msg.Data + Msg.Data);
      end));
  end;
  if Request.Path = '/any' then
  begin
    var Options := TWebSocketAcceptOptions.Default;
    Options.AllowedOrigins := ['*'];
    Exit(TWebSocket.Accept(Request, Options,
      procedure(Ws: TWebSocket)
      begin
        Ws.SendText('hello');
      end));
  end;
  if Request.Path = '/fail' then
    Exit(TWebSocket.Accept(Request,
      procedure(Ws: TWebSocket)
      begin
        Ws.Receive;
        raise EInvalidOperation.Create('the procedure failed');
      end));
  if Request.Path = '/gone' then
    Exit(TWebSocket.Accept(Request,
      procedure(Ws: TWebSocket)
      begin
        // The client goes without a closing handshake: not a failure to report
        Ws.Receive;
      end));
  if Request.Path = '/check' then
  begin
    var Text := 'IsUpgradeRequest=' + BoolToStr(TWebSocket.IsUpgradeRequest(Request), True);
    try
      TWebSocket.Accept(Request, nil);
    except
      on E: EArgumentNilException do
        Text := Text + '; ' + E.Message;
    end;
    var Bad := TWebSocketAcceptOptions.Default;
    Bad.Subprotocols := ['a b'];
    try
      TWebSocket.Accept(Request, Bad, procedure(Ws: TWebSocket) begin end);
    except
      on E: EArgumentException do
        Text := Text + '; ' + E.Message;
    end;
    Bad := TWebSocketAcceptOptions.Default;
    Bad.AllowedOrigins := [''];
    try
      TWebSocket.Accept(Request, Bad, procedure(Ws: TWebSocket) begin end);
    except
      on E: EArgumentException do
        Text := Text + '; ' + E.Message;
    end;
    Bad := TWebSocketAcceptOptions.Default;
    Bad.WebSocket.MaxMessageSize := 124;
    try
      TWebSocket.Accept(Request, Bad, procedure(Ws: TWebSocket) begin end);
    except
      on E: EArgumentOutOfRangeException do
        Text := Text + '; ' + E.Message;
    end;
    Exit(THttpServerResponse.Text(Text));
  end;
  Result := THttpServerResponse.Text('not found', 404);
end;

function Options(const Origin: string; const Subprotocols: TArray<string>): TWebSocketClientOptions;
begin
  Result := TWebSocketClientOptions.Default;
  Result.Proxy := TProxySettings.None;
  Result.Origin := Origin;
  Result.Subprotocols := Subprotocols;
end;

procedure TryConnect(const Path, Origin: string);
begin
  try
    var Ws := TWebSocket.Connect(Base + Path, Options(Origin, []));
    WriteLn(Path, ' (', Origin, '): ', Ws.Receive.Text);
    for var Msg in Ws do
      WriteLn('unexpected ', Msg.Text);
    WriteLn('  closed with ', Ws.CloseCode);
  except
    on E: EWebSocketHandshakeError do
      WriteLn(Path, ' (', Origin, '): ', E.StatusCode, ' ', E.Message);
  end;
end;

// Sends a request by hand and prints the status line and the headers that matter.
procedure Raw(const Request: string);
begin
  var Client := TTcpClient.Connect(Server.LocalEndPoints[0]);
  try
    var Bytes := TEncoding.UTF8.GetBytes(Request);
    Client.WriteBuffer(Bytes, Length(Bytes));
    var Reader := THttpReader.Create(Client, THttpLimits.ClientDefault);
    var Head := Reader.ReadResponseHead;
    var Body := Reader.OpenResponseBody(Head, 'GET');
    var Text := '';
    var Buffer: TBytes;
    SetLength(Buffer, 200);
    var N := Body.Read(Buffer, 0, Length(Buffer));
    while N > 0 do
    begin
      Text := Text + TEncoding.UTF8.GetString(Buffer, 0, N);
      N := Body.Read(Buffer, 0, Length(Buffer));
    end;
    Write(Head.StatusCode, ' ', Text);
    if Head.Headers.Contains('Sec-WebSocket-Version') then
      Write(' [Sec-WebSocket-Version: ', Head.Headers.Value('Sec-WebSocket-Version'), ']');
    WriteLn;
  finally
    Client.Close;
  end;
end;

const
  Upgrade = 'Upgrade: websocket'#13#10'Connection: keep-alive, Upgrade'#13#10;
  Key = 'Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ=='#13#10;
  Version = 'Sec-WebSocket-Version: 13'#13#10;

begin
  Server := THttpServer.Create(Handle);
  Server.Listen(TIPEndPoint.Parse('127.0.0.1:0'));
  Server.OnError :=
    procedure(Request: THttpServerRequest; E: Exception)
    begin
      WriteLn('OnError: ', Request.Path, ': ', E.ClassName, ': ', E.Message);
    end;
  Base := 'ws://' + Server.LocalEndPoints[0].ToString;
  var Running := TTask.Future(
    procedure
    begin
      Server.Run;
    end);

  WriteLn('-- round trip and subprotocol');
  var Ws := TWebSocket.Connect(Base + '/echo', Options('', ['v1', 'v2']));
  WriteLn('subprotocol: ', Ws.Subprotocol, '; accept header: ', Ws.ResponseHeaders.Value('Sec-WebSocket-Protocol'));
  Ws.SendText('hi');
  WriteLn(Ws.Receive.Text);
  Ws.SendBinary([1, 2]);
  WriteLn('binary of ', Length(Ws.Receive.Data), ' bytes');
  Ws.Close(1000, 'done');
  WriteLn('client closed with ', Ws.CloseCode, ' ', Ws.CloseReason);
  Ws := TWebSocket.Connect(Base + '/echo', Options('', ['v3']));
  WriteLn('no common subprotocol: [', Ws.Subprotocol, ']');
  Ws.Close;

  WriteLn('-- origins');
  Ws := TWebSocket.Connect(Base + '/echo', Options('http://' + Server.LocalEndPoints[0].ToString, []));
  WriteLn('same host and port: open');
  Ws.Close;
  Ws := TWebSocket.Connect(Base + '/echo', Options('HTTPS://APP.TEST', []));
  WriteLn('allowed origin (case ignored): open');
  Ws.Close;
  TryConnect('/echo', 'https://evil.test');
  TryConnect('/echo', 'http://127.0.0.1:1');
  TryConnect('/echo', 'null');
  TryConnect('/any', 'https://evil.test');

  WriteLn('-- refused requests');
  Raw('GET /echo HTTP/1.1'#13#10'Host: a'#13#10#13#10);
  Raw('POST /echo HTTP/1.1'#13#10'Host: a'#13#10 + Upgrade + Key + Version + 'Content-Length: 0'#13#10#13#10);
  Raw('GET /echo HTTP/1.1'#13#10'Host: a'#13#10'Upgrade: h2c'#13#10'Connection: Upgrade'#13#10 + Key + Version + #13#10);
  Raw('GET /echo HTTP/1.1'#13#10'Host: a'#13#10'Upgrade: websocket'#13#10 + Key + Version + #13#10);
  Raw('GET /echo HTTP/1.1'#13#10'Host: a'#13#10 + Upgrade + Key + 'Sec-WebSocket-Version: 8'#13#10#13#10);
  Raw('GET /echo HTTP/1.1'#13#10'Host: a'#13#10 + Upgrade + Key + #13#10);
  Raw('GET /echo HTTP/1.1'#13#10'Host: a'#13#10 + Upgrade + 'Sec-WebSocket-Key: short'#13#10 + Version + #13#10);
  Raw('GET /echo HTTP/1.0'#13#10'Host: a'#13#10 + Upgrade + Key + Version + #13#10);

  WriteLn('-- IsUpgradeRequest and the argument checks');
  Raw('GET /check HTTP/1.1'#13#10'Host: a'#13#10 + Upgrade + Key + Version + #13#10);
  Raw('GET /check HTTP/1.1'#13#10'Host: a'#13#10#13#10);

  WriteLn('-- the end of the procedure');
  Ws := TWebSocket.Connect(Base + '/fail', Options('', []));
  Ws.SendText('go');
  try
    Ws.Receive;
  except
    on E: EWebSocketClosed do
      WriteLn('failed procedure: ', E.Message);
  end;
  Ws := TWebSocket.Connect(Base + '/gone', Options('', []));
  Ws := nil;
  TTask.Yield;

  WriteLn('-- the server shuts down');
  Ws := TWebSocket.Connect(Base + '/echo', Options('', []));
  Ws.SendText('before');
  WriteLn(Ws.Receive.Text);
  Server.Shutdown;
  for var Msg in Ws do
    WriteLn('unexpected ', Msg.Text);
  WriteLn('closed by the server with ', Ws.CloseCode);
  Running.Wait;
  WriteLn('stopped');
end.
