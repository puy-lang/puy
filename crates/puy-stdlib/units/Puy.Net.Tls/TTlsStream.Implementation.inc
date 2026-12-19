constructor TTlsStream.Create(
  const Inner: TStream;
  const Options: TTlsClientOptions;
  OwnsInner: Boolean
);
begin
  inherited Create;
  if Inner = nil then
    raise EArgumentNilException.Create('TTlsStream.Create: the inner stream is nil');
  var Trust: TTlsTrustData := nil;
  if Options.Trust <> nil then
    Trust := Options.Trust.FData;
  FSession := TTlsSession.Create(
    Options.ServerName,
    Options.Alpn,
    Options.MinVersion = TTlsVersion.Tls13,
    Options.DangerousAcceptAnyCertificate,
    Trust,
    Options.ClientCertificatePem,
    Options.ClientPrivateKeyPem
  );
  FPeerName := Options.ServerName;
  FInner := Inner;
  FOwnsInner := OwnsInner;
  FHandshakeLock := TMutex.Create;
  FFlushLock := TMutex.Create;
end;

constructor TTlsStream.CreateServer(
  const Inner: TStream;
  const Options: TTlsServerOptions;
  OwnsInner: Boolean
);
begin
  inherited Create;
  if Inner = nil then
    raise EArgumentNilException.Create('TTlsStream.CreateServer: the inner stream is nil');
  var Trust: TTlsTrustData := nil;
  if (Options.ClientAuth <> TTlsClientAuth.None) and (Options.ClientTrust <> nil) then
    Trust := Options.ClientTrust.FData;
  FSession := TTlsSession.CreateServer(
    Options.CertificatePem,
    Options.PrivateKeyPem,
    Options.Alpn,
    Options.MinVersion = TTlsVersion.Tls13,
    Ord(Options.ClientAuth),
    Trust
  );
  FPeerName := 'a client';
  FInner := Inner;
  FOwnsInner := OwnsInner;
  FHandshakeLock := TMutex.Create;
  FFlushLock := TMutex.Create;
end;

class function TTlsStream.Connect(const Host: string; Port: Word; Timeout: Integer): TTlsStream;
begin
  var Options := Default(TTlsClientOptions);
  Result := Connect(Host, Port, Options, Timeout);
end;

class function TTlsStream.Connect(
  const Host: string;
  Port: Word;
  const Options: TTlsClientOptions;
  Timeout: Integer
): TTlsStream;
begin
  var Client := TTcpClient.Connect(Host, Port, Timeout);
  var Effective := Options;
  if Effective.ServerName = '' then
    Effective.ServerName := Host;
  Result := TTlsStream.Create(Client, Effective);
end;

procedure TTlsStream.BeginRead;
begin
  CheckUsable;
  if FReading then
    raise EStreamError.Create('another read on the TLS stream is in progress');
  FReading := True;
end;

procedure TTlsStream.BeginWrite;
begin
  CheckUsable;
  if FWriting then
    raise EStreamError.Create('another write on the TLS stream is in progress');
  FWriting := True;
end;

procedure TTlsStream.RaiseTlsError(Reason: TTlsErrorReason; const Fingerprint, Detail: string);
begin
  MarkBroken;
  var Phase := 'handshake';
  if FHandshakeComplete then
    Phase := 'connection';
  var E := ETlsError.Create('TLS ' + Phase + ' with ' + FPeerName + ' failed: ' + Detail);
  E.FReason := Reason;
  E.FBlockedCertificate := Fingerprint;
  E.ErrorKind := TIOErrorKind.ekOther;
  E.ErrorCode := 0;
  raise E;
end;

// Sends the ciphertext the session has queued. With Wait = False (a reader), a task already
// sending leaves the bytes to it instead of waiting: the reader then never waits behind a
// write that the peer may not read until this side reads.
procedure TTlsStream.FlushCiphertext(Wait: Boolean);
begin
  // A task waiting for the lock also sends the bytes queued meanwhile, so a reader need not
  // wait behind it either.
  if (FFlushers > 0) and not Wait then
    Exit;
  Inc(FFlushers);
  try
    FFlushLock.Acquire;
    try
      // Keep the transport alive across an I/O wait, even if another task closes this wrapper.
      var Inner := FInner;
      try
        // Bytes queued by a reader while this task waited go out after this task's own.
        while FSession <> nil do
        begin
          var Bytes := FSession.Outgoing;
          if Length(Bytes) = 0 then
            Break;
          var Done := 0;
          while Done < Length(Bytes) do
          begin
            var Remaining := Length(Bytes) - Done;
            var N := Inner.Write(Bytes, Done, Remaining);
            if (N <= 0) or (N > Remaining) then
              raise EWriteError.Create('cannot write TLS ciphertext to the inner stream');
            Inc(Done, N);
          end;
        end;
      except
        // Once ciphertext is handed to the transport, a failed write may have sent part of it.
        MarkBroken;
        raise;
      end;
    finally
      FFlushLock.Release;
    end;
  finally
    Dec(FFlushers);
  end;
end;

procedure TTlsStream.ReceiveCiphertext;
begin
  var Bytes: TBytes;
  SetLength(Bytes, 16384);
  var Inner := FInner;
  var Count := Inner.Read(Bytes, Length(Bytes));
  CheckUsable;
  if Count = 0 then
  begin
    if FHandshakeComplete then
      RaiseTlsError(
        TTlsErrorReason.Truncated,
        '',
        'the peer closed the connection without close_notify'
      );
    RaiseTlsError(TTlsErrorReason.Other, '', 'the peer closed the connection during the handshake');
  end;
  var Failure := FSession.Receive(Bytes, Count);
  CheckUsable;
  if Failure.Reason <> 0 then
  begin
    try
      // Deliver rustls's fatal alert before the failing stream is marked broken.
      FlushCiphertext(False);
    except
      // Keep the TLS failure for transport errors. Cancellation, deadlines and interrupts propagate.
      on EStreamError do
      begin
      end;
      on EInOutError do
      begin
      end;
    end;
    RaiseTlsError(TTlsErrorReason(Failure.Reason - 1), Failure.Fingerprint, Failure.Detail);
  end;
end;

procedure TTlsStream.HandshakeCore;
begin
  if FHandshakeComplete then
    Exit;
  // A read and a write that start together run one handshake: the later one waits here.
  FHandshakeLock.Acquire;
  try
    // The handshake the later one waited for may have failed, or Close may have run.
    CheckUsable;
    if FHandshakeComplete then
      Exit;
    try
      FlushCiphertext;
      // Close may have run while the first write waited.
      CheckUsable;
      while FSession.Handshaking do
      begin
        ReceiveCiphertext;
        FlushCiphertext;
        CheckUsable;
      end;
      FHandshakeComplete := True;
    except
      MarkBroken;
      raise;
    end;
  finally
    FHandshakeLock.Release;
  end;
end;

procedure TTlsStream.Handshake;
begin
  CheckUsable;
  if FHandshakeComplete then
    Exit;
  if ReadTimeout = -1 then
    HandshakeCore
  else
    TTask.WithTimeout(
      Cardinal(ReadTimeout),
      procedure
      begin
        HandshakeCore;
      end
    );
end;

function TTlsStream.ReadCore(var Buffer: TBytes; Offset, Count: Integer): Integer;
begin
  BeginRead;
  try
    HandshakeCore;
    Result := 0;
    if Count = 0 then
      Exit;
    while True do
    begin
      var Plain := FSession.ReadPlaintext(Count);
      if Length(Plain) <> 0 then
      begin
        BytesCopy(Buffer, Offset, Plain, 0, Length(Plain));
        Exit(Length(Plain));
      end;
      if FSession.PeerClosed then
        Exit;
      ReceiveCiphertext;
      FlushCiphertext(False);
      CheckUsable;
    end;
  finally
    FReading := False;
  end;
end;

function TTlsStream.WriteCore(const Buffer: TBytes; Offset, Count: Integer): Integer;
begin
  BeginWrite;
  try
    HandshakeCore;
    Result := 0;
    while Result < Count do
    begin
      var N := FSession.WritePlaintext(Buffer, Offset + Result, Count - Result);
      if N = 0 then
      begin
        MarkBroken;
        raise EWriteError.Create('the TLS session did not accept plaintext');
      end;
      FlushCiphertext;
      CheckUsable;
      Inc(Result, N);
    end;
  finally
    FWriting := False;
  end;
end;

procedure TTlsStream.CloseCore;
begin
  // A TPoll sees the stream closed even while the transport stays open (OwnsInner = False).
  if FSession <> nil then
    FSession.ClosePoll;
  try
    // A write or a flush in progress or waiting would interleave its records with close_notify.
    if FHandshakeComplete and not Broken and not FWriting and (FFlushers = 0) then
      try
        FSession.SendCloseNotify;
        if CloseWriteTimeout = -1 then
          FlushCiphertext
        else
          TTask.WithTimeout(
            Cardinal(CloseWriteTimeout),
            procedure
            begin
              FlushCiphertext;
            end
          );
      except
        // Closing still releases the transport when the peer went away or the deadline expired.
      end;
  finally
    FSession := nil;
    var Inner := FInner;
    FInner := nil;
    if FOwnsInner then
      Inner.Close;
  end;
end;

function TTlsStream.PollSourceCore: TPollSource;
begin
  if not (FInner is TIOStream) then
    Exit(inherited PollSourceCore);
  Result := FSession.PollSource(TIOStream(FInner).PollSource);
end;

function TTlsStream.PollPending(Events: TPollEvents): TPollEvents;
begin
  Result := inherited PollPending(Events);
  // Decrypted plaintext is readable even when the transport has nothing to read.
  if (TPollEvent.Read in Events) and FSession.HasPendingRead then
    Include(Result, TPollEvent.Read);
  if FInner is TIOStream then
    Result := Result + TIOStream(FInner).PollPending(Events);
end;

procedure TTlsStream.CheckHandshakeComplete;
begin
  CheckUsable;
  if not FHandshakeComplete then
    raise EStreamError.Create('the TLS handshake has not completed');
end;

function TTlsStream.GetProtocolVersion: TTlsVersion;
begin
  CheckHandshakeComplete;
  Result := TTlsVersion(FSession.ProtocolVersion);
end;

function TTlsStream.GetCipherSuite: string;
begin
  CheckHandshakeComplete;
  Result := FSession.CipherSuite;
end;

function TTlsStream.GetNegotiatedAlpn: string;
begin
  CheckHandshakeComplete;
  Result := FSession.NegotiatedAlpn;
end;

function TTlsStream.GetPeerCertificates: TArray<TBytes>;
begin
  CheckHandshakeComplete;
  Result := FSession.PeerCertificates;
end;
