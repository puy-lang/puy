// The address of a TLS layer over the inner one: tls://host:port over TCP, tls+<inner> otherwise.
function TlsAddress(const Inner: string): string;
begin
  if Copy(Inner, 1, 6) = 'tcp://' then
    Result := 'tls://' + Copy(Inner, 7, MaxInt)
  else
    Result := 'tls+' + Inner;
end;

constructor TTlsDialer.Create(const Inner: IStreamDialer; const Options: TTlsClientOptions);
begin
  inherited Create;
  if Inner = nil then
    raise EArgumentNilException.Create('TTlsDialer.Create: the inner dialer is nil');
  if Options.ServerName = '' then
    raise EArgumentException.Create(
      'TTlsDialer.Create: TTlsClientOptions.ServerName must not be empty'
    );
  FInner := Inner;
  FOptions := Options;
end;

// Connects through the inner dialer and completes the handshake, so that the stream is ready
// when Dial returns.
function TTlsDialer.DialCore: TIOStream;
begin
  var Tls := TTlsStream.Create(FInner.Dial, FOptions);
  try
    Tls.Handshake;
  except
    Tls.Close;
    raise;
  end;
  Result := Tls;
end;

// The timeout covers the inner dial and the handshake together.
function TTlsDialer.Dial(Timeout: Integer): TIOStream;
begin
  if Timeout < -1 then
    raise EArgumentOutOfRangeException.Create('TTlsDialer.Dial: the timeout must be -1 or more');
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

function TTlsDialer.Address: string;
begin
  Result := TlsAddress(FInner.Address);
end;
