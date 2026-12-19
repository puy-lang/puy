type
  // An address string taken apart (docs/spec/stdlib/Puy.Net.Transport/README.md 3).
  TTransportAddress = record
    Scheme: string;
    Host: string;
    Port: Integer;
    // The path of unix:, the name of pipe:, the path and the query of ws:// and wss:// ('/'
    // at least).
    Path: string;
    // The host and the port as written (ws:// and wss://), for the URL of the handshake
    Authority: string;
  end;

procedure RaiseBadAddress(const Caller, Address, Reason: string);
begin
  raise EArgumentException.Create(
    Format('%s: cannot read the address ''%s'': %s', [Caller, Address, Reason])
  );
end;

// Reads the host and the port after the // of tcp://, tls://, ws:// and wss://. The host may be
// empty only when Listening, and so may the port be 0. Without a port, the port is DefaultPort
// (0 when a port is needed).
procedure ReadHostPort(
  const Caller, Address, Authority: string;
  Listening: Boolean;
  DefaultPort: Integer;
  var Parsed: TTransportAddress
);
begin
  var PortText: string;
  if Copy(Authority, 1, 1) = '[' then
  begin
    var Close := Pos(']', Authority);
    if Close = 0 then
      RaiseBadAddress(Caller, Address, 'the IPv6 address has no closing '']''');
    Parsed.Host := Copy(Authority, 2, Close - 2);
    if Parsed.Host = '' then
      RaiseBadAddress(Caller, Address, 'the IPv6 address is empty');
    // Only an IPv6 literal stands in brackets, so that the address reads back the same.
    var IP: TIPAddress;
    if not TIPAddress.TryParse(Parsed.Host, IP) or (IP.Family <> TAddressFamily.IPv6) then
      RaiseBadAddress(Caller, Address, 'only an IPv6 address may be in brackets');
    var After := Copy(Authority, Close + 1, MaxInt);
    if (After = '') and (DefaultPort > 0) then
      PortText := IntToStr(DefaultPort)
    else
    begin
      if Copy(After, 1, 1) <> ':' then
        RaiseBadAddress(Caller, Address, 'the port is missing');
      PortText := Copy(After, 2, MaxInt);
    end;
  end
  else
  begin
    var Colon := LastDelimiter(':', Authority);
    if (Colon = 0) and (DefaultPort > 0) then
    begin
      Parsed.Host := Authority;
      PortText := IntToStr(DefaultPort);
    end
    else
    begin
      if Colon = 0 then
        RaiseBadAddress(Caller, Address, 'the port is missing');
      Parsed.Host := Copy(Authority, 1, Colon - 1);
      if Pos(':', Parsed.Host) > 0 then
        RaiseBadAddress(Caller, Address, 'an IPv6 address must be in brackets');
      PortText := Copy(Authority, Colon + 1, MaxInt);
    end;
  end;
  if (Parsed.Host = '') and not Listening then
    RaiseBadAddress(Caller, Address, 'the host is missing');
  if PortText = '' then
    RaiseBadAddress(Caller, Address, 'the port is missing');
  var Lowest := 1;
  if Listening then
    Lowest := 0;
  var Port := 0;
  // Leading zeros are refused, as in TIPEndPoint.Parse.
  var LeadingZero := (Length(PortText) > 1) and (PortText[1] = '0');
  for var Ch in PortText do
  begin
    if LeadingZero or (Ch < '0') or (Ch > '9') or (Port > 65535) then
    begin
      Port := -1;
      Break;
    end;
    Port := Port * 10 + Ord(Ch) - Ord('0');
  end;
  if (Port < Lowest) or (Port > 65535) then
    RaiseBadAddress(
      Caller,
      Address,
      Format('the port must be a number from %d to 65535', [Lowest])
    );
  Parsed.Port := Port;
end;

function ParseAddress(const Caller, Address: string; Listening: Boolean): TTransportAddress;
begin
  Result := Default(TTransportAddress);
  var Colon := Pos(':', Address);
  if Colon <= 1 then
    RaiseBadAddress(Caller, Address, 'the scheme is missing');
  Result.Scheme := LowerCase(Copy(Address, 1, Colon - 1));
  var Rest := Copy(Address, Colon + 1, MaxInt);
  if (Result.Scheme = 'tcp') or (Result.Scheme = 'tls') then
  begin
    if Copy(Rest, 1, 2) <> '//' then
      RaiseBadAddress(
        Caller,
        Address,
        'the address must have the form ' + Result.Scheme + '://host:port'
      );
    var Authority := Copy(Rest, 3, MaxInt);
    if LastDelimiter('/?#', Authority) > 0 then
      RaiseBadAddress(Caller, Address, 'there is more after the port');
    ReadHostPort(Caller, Address, Authority, Listening, 0, Result);
  end
  else if (Result.Scheme = 'ws') or (Result.Scheme = 'wss') then
  begin
    if Copy(Rest, 1, 2) <> '//' then
      RaiseBadAddress(
        Caller,
        Address,
        'the address must have the form ' + Result.Scheme + '://host[:port][/path]'
      );
    if Pos('#', Rest) > 0 then
      RaiseBadAddress(Caller, Address, 'a WebSocket address must not have a fragment');
    // The authority ends at the path or the query.
    var Authority := Copy(Rest, 3, MaxInt);
    var Mark := 0;
    for var I := 1 to Length(Authority) do
      if (Authority[I] = '/') or (Authority[I] = '?') then
      begin
        Mark := I;
        Break;
      end;
    if Mark > 0 then
    begin
      Result.Path := Copy(Authority, Mark, MaxInt);
      Authority := Copy(Authority, 1, Mark - 1);
    end;
    if Pos('@', Authority) > 0 then
      RaiseBadAddress(Caller, Address, 'a user name or a password cannot be in the address');
    if Copy(Result.Path, 1, 1) <> '/' then
      Result.Path := '/' + Result.Path;
    Result.Authority := Authority;
    var DefaultPort := 80;
    if Result.Scheme = 'wss' then
      DefaultPort := 443;
    ReadHostPort(Caller, Address, Authority, Listening, DefaultPort, Result);
  end
  else if Result.Scheme = 'unix' then
  begin
    Result.Path := Rest;
    if Copy(Rest, 1, 2) = '//' then
    begin
      if (Length(Rest) > 2) and (Copy(Rest, 3, 1) <> '/') then
        RaiseBadAddress(
          Caller,
          Address,
          'a unix:// address must have an empty host (unix:///path)'
        );
      Result.Path := Copy(Rest, 3, MaxInt);
    end;
    if Result.Path = '' then
      RaiseBadAddress(Caller, Address, 'the path is missing');
  end
  else if Result.Scheme = 'pipe' then
  begin
    Result.Path := Rest;
    if Result.Path = '' then
      RaiseBadAddress(Caller, Address, 'the name is missing');
  end
  else
    RaiseBadAddress(Caller, Address, 'the scheme ''' + Result.Scheme + ''' is not known');
end;

// Default(TTransportOptions), where the name Default means the class function.
function ZeroTransportOptions: TTransportOptions;
begin
  Result := Default(TTransportOptions);
end;

class function TTransportOptions.Default: TTransportOptions;
begin
  Result := ZeroTransportOptions;
  Result.WebSocket := TWebSocketClientOptions.Default;
  // A dialer goes directly unless a proxy is set (as tcp:// and tls://)
  Result.WebSocket.Proxy := TProxySettings.None;
end;

// The layers of ws:// and wss://: TCP (through the proxy of Options.WebSocket.Proxy if it names
// one), TLS for wss://, and the WebSocket.
function MakeWebSocketDialer(
  const Parsed: TTransportAddress;
  const Options: TTransportOptions
): IStreamDialer;
begin
  var Url := Parsed.Scheme + '://' + Parsed.Authority + Parsed.Path;
  var Inner: IStreamDialer;
  var ProxyUrl := Options.WebSocket.Proxy.ProxyFor(Url);
  if ProxyUrl <> '' then
  begin
    // CONNECT carries the caller's User-Agent and Proxy-Authorization, as TWebSocket.Connect.
    var Given := THttpHeaders.Create;
    if Options.WebSocket.Headers <> nil then
      for var Header in Options.WebSocket.Headers do
        if SameText(Header.Name, 'User-Agent') or SameText(Header.Name, 'Proxy-Authorization') then
          Given.Add(Header.Name, Header.Value);
    var Proxy := THttpProxyDialer.Create(ProxyUrl, Parsed.Host, Parsed.Port, Given);
    Proxy.Limits := Options.WebSocket.Limits;
    Inner := Proxy;
  end
  else
    Inner := TTcpDialer.Create(Parsed.Host, Word(Parsed.Port));
  if Parsed.Scheme = 'wss' then
  begin
    var Tls := Options.Tls;
    if Tls.ServerName = '' then
      Tls.ServerName := Parsed.Host;
    // The handshake is HTTP/1.1, as TWebSocket.Connect asks for.
    Tls.Alpn := ['http/1.1'];
    Inner := TTlsDialer.Create(Inner, Tls);
  end;
  Result := TWebSocketDialer.Create(Inner, Url, Options.WebSocket);
end;

function MakeDialer(
  const Caller, Address: string;
  const Options: TTransportOptions
): IStreamDialer;
begin
  var Parsed := ParseAddress(Caller, Address, False);
  if (Parsed.Scheme = 'ws') or (Parsed.Scheme = 'wss') then
    Result := MakeWebSocketDialer(Parsed, Options)
  else if Parsed.Scheme = 'tcp' then
    Result := TTcpDialer.Create(Parsed.Host, Word(Parsed.Port))
  else if Parsed.Scheme = 'tls' then
  begin
    var Tls := Options.Tls;
    if Tls.ServerName = '' then
      Tls.ServerName := Parsed.Host;
    Result := TTlsDialer.Create(TTcpDialer.Create(Parsed.Host, Word(Parsed.Port)), Tls);
  end
  else if Parsed.Scheme = 'unix' then
    Result := TUnixDialer.Create(Parsed.Path)
  else
    Result := TNamedPipeDialer.Create(Parsed.Path);
end;

class function TTransport.Dialer(const Address: string): IStreamDialer;
begin
  Result := MakeDialer('TTransport.Dialer', Address, TTransportOptions.Default);
end;

class function TTransport.Dialer(
  const Address: string;
  const Options: TTransportOptions
): IStreamDialer;
begin
  Result := MakeDialer('TTransport.Dialer', Address, Options);
end;

class function TTransport.Dial(const Address: string; Timeout: Integer): TIOStream;
begin
  if Timeout < -1 then
    raise EArgumentOutOfRangeException.Create('TTransport.Dial: the timeout must be -1 or more');
  Result := MakeDialer('TTransport.Dial', Address, TTransportOptions.Default).Dial(Timeout);
end;

// Listens on TCP at the host and the port of Parsed (all the addresses if the host is empty).
function ListenTcp(const Parsed: TTransportAddress): IStreamListener;
begin
  if Parsed.Host = '' then
    Exit(TTcpListener.Listen(Word(Parsed.Port)));
  var IP: TIPAddress;
  if not TIPAddress.TryParse(Parsed.Host, IP) then
  begin
    var Addresses := TDns.Resolve(Parsed.Host);
    // A host that resolves a name to no address fails as one that cannot resolve it.
    if Length(Addresses) = 0 then
    begin
      var E := ESocketError.Create(
        Format('cannot resolve host ''%s'': host not found', [Parsed.Host])
      );
      E.ErrorKind := TIOErrorKind.ekHostNotFound;
      raise E;
    end;
    IP := Addresses[0];
  end;
  Result := TTcpListener.Listen(TIPEndPoint.Create(IP, Word(Parsed.Port)));
end;

class function TTransport.Listen(const Address: string): IStreamListener;
begin
  var Parsed := ParseAddress('TTransport.Listen', Address, True);
  if Parsed.Scheme = 'tcp' then
    Result := ListenTcp(Parsed)
  else if Parsed.Scheme = 'ws' then
  begin
    if Pos('?', Parsed.Path) > 0 then
      raise EArgumentException.Create(
        Format(
          'TTransport.Listen: cannot listen on ''%s'': a listening address must not have a query',
          [Address]
        )
      );
    Result := TWebSocketListener.Create(ListenTcp(Parsed), Parsed.Path);
  end
  else if Parsed.Scheme = 'wss' then
    raise EArgumentException.Create(
      Format(
        'TTransport.Listen: cannot listen on ''%s'': the certificate cannot be given in the ' +
            'address; wrap a TTlsListener in TWebSocketListener',
        [Address]
      )
    )
  else if Parsed.Scheme = 'tls' then
    raise EArgumentException.Create(
      Format(
        'TTransport.Listen: cannot listen on ''%s'': the certificate cannot be given in the ' +
            'address; wrap the listener in TTlsListener',
        [Address]
      )
    )
  else if Parsed.Scheme = 'unix' then
    Result := TUnixListener.Listen(Parsed.Path)
  else
    Result := TNamedPipeListener.Listen(Parsed.Path);
end;
