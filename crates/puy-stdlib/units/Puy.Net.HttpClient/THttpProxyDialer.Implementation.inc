{ THttpProxyDialer }

constructor THttpProxyDialer.Create(
  const Proxy, Host: string;
  Port: Integer;
  const Headers: THttpHeaders
);
begin
  inherited Create;
  if Host = '' then
    raise EArgumentException.Create('THttpProxyDialer.Create: the host name is empty');
  if (Port < 1) or (Port > 65535) then
    raise EArgumentOutOfRangeException.Create(
      'THttpProxyDialer.Create: the port must be a number from 1 to 65535'
    );
  FProxy := ParseProxy(Proxy);
  FProxyText := Proxy;
  FHost := Host;
  FPort := Port;
  FHeaders := THttpHeaders.Create;
  if Headers <> nil then
    for var Header in Headers do
      if not SameText(Header.Name, 'Host') then
        FHeaders.Add(Header.Name, Header.Value);
  FLimits := THttpLimits.ClientDefault;
end;

procedure THttpProxyDialer.SetLimits(const Value: THttpLimits);
begin
  // The reader checks the limits with the messages of THttpLimits.
  THttpReader.Create(nil, Value);
  FLimits := Value;
end;

// Connects to the proxy and asks it for a tunnel to the target with CONNECT.
function THttpProxyDialer.DialCore: TIOStream;
begin
  var Client := TTcpClient.Connect(FProxy.Host, FProxy.Port);
  try
    var Head := THttpRequestHead.Create;
    Head.Method := 'CONNECT';
    Head.Target := HttpHostText(FHost) + ':' + IntToStr(FPort);
    Head.Headers.Add('Host', Head.Target);
    for var Header in FHeaders do
      Head.Headers.Add(Header.Name, Header.Value);
    // A Proxy-Authorization of the caller wins over the proxy URL's user name and password.
    var CredentialsSent := FHeaders.Contains('Proxy-Authorization');
    if not CredentialsSent and HasCredentials(FProxy) then
    begin
      Head.Headers.Add('Proxy-Authorization', HttpBasicCredentials(FProxy));
      CredentialsSent := True;
    end;
    THttpWriter.Create(Client).WriteRequestHead(Head, 0).Close;
    var Answer := THttpReader.Create(Client, FLimits).ReadResponseHead;
    if Answer = nil then
      raise EHttpProtocolError.Create('the proxy closed the connection before answering CONNECT');
    if (Answer.StatusCode < 200) or (Answer.StatusCode > 299) then
      RaiseProxyFailure(FProxy, CredentialsSent, Answer, 'CONNECT to `' + Head.Target + '`');
  except
    Client.Close;
    raise;
  end;
  Result := Client;
end;

// The timeout covers the connection to the proxy and its answer to CONNECT together.
function THttpProxyDialer.Dial(Timeout: Integer): TIOStream;
begin
  if Timeout < -1 then
    raise EArgumentOutOfRangeException.Create(
      'THttpProxyDialer.Dial: the timeout must be -1 or more'
    );
  if Timeout = -1 then
    Exit(DialCore);
  Result := TTask.WithTimeout<TIOStream>(
    Cardinal(Timeout),
    function: TIOStream
    begin
      Result := DialCore;
    end
  );
end;

// tcp://host:port of the target, then the proxy without its user name and password.
function THttpProxyDialer.Address: string;
begin
  Result := 'tcp://' + HttpHostText(FHost) + ':' + IntToStr(FPort) + ' via http://' +
      Authority(FProxy);
end;
