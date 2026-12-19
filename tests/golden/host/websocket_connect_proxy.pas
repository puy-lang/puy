// puy-test: test-net, clock=0, random=12345
program WebSocketConnectProxy;

// TWebSocket.Connect goes through an http:// proxy with CONNECT for ws:// (HttpProxy) as well as
// wss:// (HttpsProxy), as THTTPClient does: the CONNECT request (target, Host, the caller's
// User-Agent and Proxy-Authorization, the proxy URL's user name and password), the handshake
// through the tunnel without Proxy-Authorization, NoProxy, and the errors of a proxy that
// refuses (403, 407) or closes without an answer. TTransport goes through the proxy only when
// TTransportOptions.WebSocket.Proxy names one. The proxy and the server are written here over
// TTcpListener.
uses
  System.SysUtils, System.Classes, System.StrUtils, System.Generics.Collections, System.Hash,
  System.NetEncoding, Puy.Net.Sockets, Puy.Net.Http, Puy.Net.HttpClient, Puy.Net.Transport,
  Puy.Net.WebSocket, Puy.Tasks;

var
  Log: TList<string>;
  ServerPort: Integer;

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
    // The other direction may have closed the connection (EStreamError).
    on Exception do
    begin
    end;
  end;
  Into.Close;
end;

// One connection to the proxy: answers its CONNECT by the target's host, and for good.test joins
// it to the WebSocket server.
procedure ServeProxy(Connection: TTcpClient);
begin
  var Head := THttpReader.Create(Connection, THttpLimits.ServerDefault).ReadRequestHead;
  var Line := 'proxy: ' + Head.Method + ' ' + Head.Target;
  for var Header in Head.Headers do
    Line := Line + ' ' + Header.Name + '=' + Header.Value;
  Log.Add(Line);
  if StartsStr('refuse.test:', Head.Target) then
    Connection.WriteText('HTTP/1.1 403 Forbidden'#13#10'Content-Length: 0'#13#10#13#10)
  else if StartsStr('locked.test:', Head.Target) then
    Connection.WriteText('HTTP/1.1 407 Proxy Authentication Required'#13#10'Content-Length: 0'#13#10#13#10)
  else if StartsStr('good.test:', Head.Target) then
  begin
    var Upstream := TTcpClient.Connect('127.0.0.1', ServerPort);
    Connection.WriteText('HTTP/1.1 200 Connection established'#13#10#13#10);
    var Back := TTask.Future(
      procedure
      begin
        Pump(Upstream, Connection);
      end);
    Pump(Connection, Upstream);
    Back.Wait;
    Exit;
  end;
  Connection.Close;
end;

// One connection to the WebSocket server: accepts the handshake and echoes text messages.
procedure ServeWebSocket(Connection: TTcpClient);
begin
  var Request := THttpReader.Create(Connection, THttpLimits.ServerDefault).ReadRequestHead;
  var Line := 'server: ' + Request.Method + ' ' + Request.Target;
  for var Header in Request.Headers do
    if not StartsText('Sec-WebSocket-', Header.Name) then
      Line := Line + ' ' + Header.Name + '=' + Header.Value.Replace(IntToStr(ServerPort), '<port>');
  Log.Add(Line);
  var Accept := TNetEncoding.Base64.EncodeBytesToString(
    THashSHA1.GetHashBytes(Request.Headers.Value('Sec-WebSocket-Key') + '258EAFA5-E914-47DA-95CA-C5AB0DC85B11'));
  Connection.WriteText('HTTP/1.1 101 Switching Protocols'#13#10'Upgrade: websocket'#13#10 +
    'Connection: Upgrade'#13#10'Sec-WebSocket-Accept: ' + Accept + #13#10#13#10);
  var Ws := TWebSocket.CreateServer(Connection);
  for var Msg in Ws do
    Ws.SendText('echo ' + Msg.Text);
end;

// Accepts connections on Listener and serves each in its own task until canceled.
function Accepting(const Listener: TTcpListener; const Serve: TProc<TTcpClient>): ITask;
begin
  Result := TTask.Future(
    procedure
    begin
      TTask.Group(
        procedure(Group: TTaskGroup)
        begin
          while True do
          begin
            var Connection := Listener.Accept;
            Group.Future(
              procedure
              begin
                Serve(Connection);
              end);
          end;
        end);
    end);
end;

procedure Roundtrip(const Url: string; const Options: TWebSocketClientOptions);
begin
  var Ws := TWebSocket.Connect(Url, Options);
  Ws.SendText(Url);
  WriteLn(Ws.Receive.Text.Replace(IntToStr(ServerPort), '<port>'));
  Ws.Close;
end;

begin
  Log := TList<string>.Create;
  var ServerListener := TTcpListener.Listen(TIPEndPoint.Parse('127.0.0.1:0'));
  ServerPort := ServerListener.LocalEndPoint.Port;
  var Serving := Accepting(ServerListener, ServeWebSocket);
  var ProxyListener := TTcpListener.Listen(TIPEndPoint.Parse('127.0.0.1:0'));
  var Proxy := ProxyListener.LocalEndPoint.ToString;
  var Proxying := Accepting(ProxyListener, ServeProxy);

  var Options := TWebSocketClientOptions.Default;
  Options.Proxy := TProxySettings.None;
  Options.Proxy.HttpProxy := 'http://' + Proxy;
  Roundtrip('ws://good.test/plain', Options);
  Roundtrip('ws://good.test:8080/port', Options);
  Options.Proxy.HttpProxy := 'http://user:p%40ss@' + Proxy;
  Roundtrip('ws://good.test/credentials', Options);
  Options.Headers := THttpHeaders.Create;
  Options.Headers.Add('User-Agent', 'test-agent/1');
  Options.Headers.Add('Proxy-Authorization', 'Basic Y2FsbGVyOmtleQ==');
  Roundtrip('ws://good.test/caller', Options);
  // wss:// takes HttpsProxy; with none, this one goes directly.
  Options.Headers := nil;
  Options.Proxy.HttpProxy := '';
  Options.Proxy.HttpsProxy := 'http://' + Proxy;
  Roundtrip('ws://127.0.0.1:' + IntToStr(ServerPort) + '/direct', Options);
  Options.Proxy.HttpProxy := 'http://' + Proxy;
  Options.Proxy.NoProxy := '127.0.0.1';
  Roundtrip('ws://127.0.0.1:' + IntToStr(ServerPort) + '/no-proxy', Options);

  var URLs: TArray<string> := ['ws://refuse.test/', 'ws://locked.test/', 'ws://silent.test/'];
  for var URL in URLs do
    try
      TWebSocket.Connect(URL, Options);
    except
      on E: Exception do
        WriteLn(URL, ': ', E.ClassName, ': ', E.Message.Replace(Proxy, '<proxy>'));
    end;
  Options.Proxy.HttpProxy := 'http://user:pw@' + Proxy;
  try
    TWebSocket.Connect('ws://locked.test/', Options);
  except
    on E: Exception do
      WriteLn('with credentials: ', E.ClassName, ': ', E.Message.Replace(Proxy, '<proxy>'));
  end;
  Options.Proxy.HttpProxy := 'socks5://' + Proxy;
  try
    TWebSocket.Connect('ws://good.test/', Options);
  except
    on E: Exception do
      WriteLn('socks5: ', E.ClassName, ': ', E.Message.Replace(Proxy, '<proxy>'));
  end;

  // TTransport: the proxy is used only when the options name one.
  var Transport := TTransportOptions.Default;
  Transport.WebSocket.Proxy.HttpProxy := 'http://' + Proxy;
  var Stream := TTransport.Dialer('ws://good.test/transport', Transport).Dial(5000) as TWebSocketStream;
  Stream.Socket.SendText('through TTransport');
  WriteLn(Stream.Socket.Receive.Text);
  Stream.Close;
  Stream := TTransport.Dial('ws://127.0.0.1:' + IntToStr(ServerPort) + '/transport-direct', 5000) as TWebSocketStream;
  Stream.Socket.SendText('direct');
  WriteLn(Stream.Socket.Receive.Text);
  Stream.Close;

  WriteLn('-- what the proxy and the server saw');
  for var Line in Log do
    WriteLn(Line);

  ProxyListener.Close;
  ServerListener.Close;
  Proxying.Cancel;
  Serving.Cancel;
  var Tasks: TArray<ITask> := [Proxying, Serving];
  for var Task in Tasks do
    try
      Task.Wait;
    except
      on Exception do
      begin
      end;
    end;
  Log.Free;
end.
