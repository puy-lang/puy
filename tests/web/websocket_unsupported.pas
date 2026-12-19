program WebSocketUnsupported;

// What the browser's WebSocket cannot do (docs/design/websocket.md 3.12): the settings that would
// change what is sent are ENotSupportedException before any connection; a ping and the close
// codes other than 1000 and 3000-4999 are too. A message over MaxMessageSize ends the connection
// (EWebSocketError with 1009), and a connection that fails is EWebSocketHandshakeError without a
// status code. The settings that only tune the connection are ignored.

uses
  Puy.Net.Http,
  Puy.Net.HttpClient,
  Puy.Net.Tls,
  Puy.Net.WebSocket,
  System.SysUtils;

var
  Base: string;

procedure Attempt(const What: string; const Options: TWebSocketClientOptions; const Url: string = '');
begin
  var Target := Url;
  if Target = '' then
    Target := Base + '/echo';
  try
    TWebSocket.Connect(Target, Options).Close;
    WriteLn(What, ': connected');
  except
    on E: ENotSupportedException do
      WriteLn(What, ': ', E.ClassName, ': ', E.Message);
  end;
end;

begin
  Base := GetEnvironmentVariable('PUY_TEST_WEBSOCKET_URL');
  var Options := TWebSocketClientOptions.Default;
  Options.Headers := THttpHeaders.Create;
  Options.Headers.Add('Authorization', 'Bearer x');
  Attempt('headers', Options);

  Options := TWebSocketClientOptions.Default;
  Options.Headers := THttpHeaders.Create;
  Attempt('empty headers', Options);

  Options := TWebSocketClientOptions.Default;
  Options.Origin := 'https://example.com';
  Attempt('origin', Options);

  Options := TWebSocketClientOptions.Default;
  Options.Tls.DangerousAcceptAnyCertificate := True;
  Attempt('tls', Options);

  Options := TWebSocketClientOptions.Default;
  Options.Proxy := TProxySettings.Create('http://127.0.0.1:3128');
  Options.Proxy.BypassLoopback := False;
  Attempt('proxy', Options);

  Options := TWebSocketClientOptions.Default;
  Attempt('user name', Options, Base.Replace('ws://', 'ws://user:pass@') + '/echo');

  // Only tuning: ignored
  Options := TWebSocketClientOptions.Default;
  Options.WebSocket.PingInterval := 10;
  Options.WebSocket.PongTimeout := 10;
  Options.WebSocket.CloseTimeout := 10;
  Options.WebSocket.WriteTimeout := 10;
  Options.Limits.MaxHeaderBytes := 1000;
  Attempt('tuning', Options);

  var Ws := TWebSocket.Connect(Base + '/echo');
  try
    Ws.Ping;
  except
    on E: ENotSupportedException do
      WriteLn('ping: ', E.Message);
  end;
  var Codes: TArray<Word> := [1001, 1003, 1011];
  for var Code in Codes do
    try
      Ws.Close(Code);
    except
      on E: ENotSupportedException do
        WriteLn('close: ', E.Message);
    end;
  Ws.Close(3000, 'app');
  WriteLn('closed with ', Ws.CloseCode);

  Options := TWebSocketClientOptions.Default;
  Options.WebSocket.MaxMessageSize := 1000;
  Ws := TWebSocket.Connect(Base + '/big', Options);
  try
    Ws.Receive;
  except
    on E: EWebSocketError do
      WriteLn('too big: ', E.ClassName, ': ', E.Message, ' (', E.CloseCode, ')');
  end;
  WriteLn('state: ', Ord(Ws.State), ', code: ', Ws.CloseCode);

  try
    TWebSocket.Connect('ws://127.0.0.1:1/');
  except
    on E: EWebSocketHandshakeError do
      WriteLn('no server: ', E.Message, ' (', E.StatusCode, ')');
  end;
end.
