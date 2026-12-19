{ TWebSocketMessage }

function TWebSocketMessage.Text: string;
begin
  if MessageType <> TWebSocketMessageType.Text then
    raise EInvalidOperation.Create('TWebSocketMessage.Text: the message is binary');
  Result := TEncoding.UTF8.GetString(Data);
end;

function TWebSocketMessage.IsText: Boolean;
begin
  Result := MessageType = TWebSocketMessageType.Text;
end;

{ TWebSocketOptions }

// Default(TWebSocketOptions), where the name Default means the class function.
function ZeroWebSocketOptions: TWebSocketOptions;
begin
  Result := Default(TWebSocketOptions);
end;

class function TWebSocketOptions.Default: TWebSocketOptions;
begin
  Result := ZeroWebSocketOptions;
  Result.MaxMessageSize := 1048576;
  Result.PingInterval := 20000;
  Result.PongTimeout := 20000;
  Result.CloseTimeout := 5000;
  Result.WriteTimeout := -1;
end;

{ TWebSocketClientOptions }

// Default(TWebSocketClientOptions), where the name Default means the class function.
function ZeroWebSocketClientOptions: TWebSocketClientOptions;
begin
  Result := Default(TWebSocketClientOptions);
end;

class function TWebSocketClientOptions.Default: TWebSocketClientOptions;
begin
  Result := ZeroWebSocketClientOptions;
  Result.WebSocket := TWebSocketOptions.Default;
  Result.Proxy := TProxySettings.FromEnvironment;
  Result.HandshakeTimeout := 10000;
  Result.Limits := THttpLimits.ClientDefault;
end;

{ TWebSocketAcceptOptions }

// Default(TWebSocketAcceptOptions), where the name Default means the class function.
function ZeroWebSocketAcceptOptions: TWebSocketAcceptOptions;
begin
  Result := Default(TWebSocketAcceptOptions);
end;

class function TWebSocketAcceptOptions.Default: TWebSocketAcceptOptions;
begin
  Result := ZeroWebSocketAcceptOptions;
  Result.WebSocket := TWebSocketOptions.Default;
end;

{ EWebSocketError }

constructor EWebSocketError.Create(const Msg: string; CloseCode: Word);
begin
  inherited Create(Msg);
  ErrorKind := TIOErrorKind.ekOther;
  FCloseCode := CloseCode;
end;

{ EWebSocketClosed }

constructor EWebSocketClosed.Create(const Msg: string; CloseCode: Word; const CloseReason: string);
begin
  inherited Create(Msg, CloseCode);
  FCloseReason := CloseReason;
end;

{ EWebSocketHandshakeError }

constructor EWebSocketHandshakeError.Create(
  const Msg: string;
  StatusCode: Integer;
  const ResponseHeaders: THttpHeaders
);
begin
  inherited Create(Msg);
  FStatusCode := StatusCode;
  if ResponseHeaders <> nil then
    for var Header in ResponseHeaders do
      FHeaders := FHeaders + [Header];
end;

function EWebSocketHandshakeError.GetResponseHeaders: THttpHeaders;
begin
  Result := THttpHeaders.Create;
  for var Header in FHeaders do
    Result.Add(Header.Name, Header.Value);
end;
