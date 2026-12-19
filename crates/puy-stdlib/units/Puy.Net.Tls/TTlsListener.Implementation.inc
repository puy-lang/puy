constructor TTlsListener.Create(const Inner: IStreamListener; const Options: TTlsServerOptions);
begin
  inherited Create;
  if Inner = nil then
    raise EArgumentNilException.Create('TTlsListener.Create: the inner listener is nil');
  // Reports the options a TLS stream refuses here rather than at the first AcceptStream.
  TTlsStream.CreateServer(TBytesStream.Create, Options).Close;
  FInner := Inner;
  FOptions := Options;
end;

// The handshake waits for the first Read or Write of the stream, so that a slow peer does not
// hold up the loop that accepts.
function TTlsListener.AcceptStream(Timeout: Integer): TIOStream;
begin
  Result := TTlsStream.CreateServer(FInner.AcceptStream(Timeout), FOptions);
end;

procedure TTlsListener.Close;
begin
  FInner.Close;
end;

function TTlsListener.Address: string;
begin
  Result := TlsAddress(FInner.Address);
end;
