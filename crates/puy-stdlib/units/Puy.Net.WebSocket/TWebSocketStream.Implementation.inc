type
  // The request of a handshake TWebSocketListener read, as Authorize takes it.
  THandshakeRequest = class(THttpServerRequest)
  public
    constructor Create(const Head: THttpRequestHead; const Connection: TStream);
  end;

constructor THandshakeRequest.Create(const Head: THttpRequestHead; const Connection: TStream);
begin
  inherited CreateFromHead(Head, Connection);
end;

{ TWebSocketStream }

const
  BrokenStreamText = 'the stream is broken: an operation on it was abandoned';
  // The body of the answer when Authorize fails, as THttpServer answers a failed handler
  ServerErrorText = 'Internal Server Error';

constructor TWebSocketStream.Create(const Socket: TWebSocket);
begin
  inherited Create;
  if Socket = nil then
    raise EArgumentNilException.Create('TWebSocketStream.Create: the WebSocket is nil');
  FSocket := Socket;
end;

constructor TWebSocketStream.CreateAccepted(
  const Inner: TIOStream;
  const Path: string;
  const Options: TWebSocketAcceptOptions
);
begin
  inherited Create;
  FInner := Inner;
  FPath := Path;
  FAcceptOptions := Options;
  FHandshakeLock := TMutex.Create;
end;

destructor TWebSocketStream.Destroy;
begin
  // No closing handshake: a destructor cannot wait for I/O (as TWebSocket)
  FDestroying := True;
  inherited Destroy;
end;

// Writes the answer that refuses a handshake, as Accept would; a failed write is left, since the
// connection ends either way.
procedure WriteRefusal(const Stream: TStream; Status: Integer; const Text, Method: string);
begin
  var Head := THttpResponseHead.Create;
  Head.StatusCode := Status;
  Head.Headers.Add('Content-Type', 'text/plain; charset=utf-8');
  Head.Headers.Add('Connection', 'close');
  if Status = UpgradeRequired then
    Head.Headers.Add('Sec-WebSocket-Version', '13');
  var Body := TEncoding.UTF8.GetBytes(Text);
  try
    var Writer := THttpWriter.Create(Stream).WriteResponseHead(Head, Length(Body), Method);
    if Length(Body) > 0 then
      Writer.WriteBuffer(Body, Length(Body));
    Writer.Close;
  except
    on E: ESocketError do
    begin
    end;
    on E: EStreamError do
    begin
    end;
  end;
end;

// The path of a request target: the part before the query.
function TargetPath(const Target: string): string;
begin
  var Mark := Pos('?', Target);
  if Mark = 0 then
    Result := Target
  else
    Result := Copy(Target, 1, Mark - 1);
end;

// Calls Options.Authorize on the request read off Inner (README.md 10.2). A target the server
// would not take is refused with 400 and its EHttpProtocolError; a failure of Authorize answers
// 500 and goes on, unless it is a cancellation, which ends the connection without an answer.
function TWebSocketStream.Authorize(
  const Inner: TIOStream;
  const Request: THttpRequestHead;
  out Identity: string
): Boolean;
begin
  Identity := '';
  if not Assigned(FAcceptOptions.Authorize) then
    Exit(True);
  var ServerRequest: THttpServerRequest;
  try
    ServerRequest := THandshakeRequest.Create(Request, Inner);
  except
    on E: EHttpProtocolError do
    begin
      WriteRefusal(Inner, E.StatusCode, E.Message, Request.Method);
      raise;
    end;
  end;
  try
    Result := Authorized(ServerRequest, FAcceptOptions.Authorize, Identity);
  except
    on E: Exception do
    begin
      if not ((E is ECanceledError) or (E is EInterrupted)) then
        WriteRefusal(Inner, THttpStatus.InternalServerError, ServerErrorText, Request.Method);
      raise;
    end;
  end;
end;

// The server's opening handshake over Inner (README.md 10): reads the request, refuses it with
// an answer and EWebSocketHandshakeError, or answers 101 and makes the server end.
procedure TWebSocketStream.AcceptHandshake(const Inner: TIOStream);
begin
  var Reader := THttpReader.Create(Inner, THttpLimits.ServerDefault);
  var Request: THttpRequestHead;
  try
    Request := Reader.ReadRequestHead;
  except
    on E: EHttpProtocolError do
    begin
      WriteRefusal(Inner, THttpStatus.BadRequest, E.Message, 'GET');
      raise;
    end;
  end;
  if Request = nil then
    raise EWebSocketHandshakeError.Create(
      'the client closed the connection before the handshake',
      0,
      nil
    );
  var Headers := Request.Headers;
  var Refused: THandshakeRefusal;
  var Path := TargetPath(Request.Target);
  if Path <> FPath then
    Refused := Refusal(THttpStatus.NotFound, 'no WebSocket is served at `' + Path + '`')
  else
  begin
    Refused := HandshakeRefusal(Request.Method, Request.Version, Headers);
    // The bytes of a body would be read as frames.
    var HasBody := Headers.Contains('Transfer-Encoding') or
        (Headers.Contains('Content-Length') and (Trim(Headers.Value('Content-Length')) <> '0'));
    if (Refused.Text = '') and HasBody then
      Refused := Refusal(THttpStatus.BadRequest, 'the WebSocket handshake must not have a body');
    var Origin: string;
    if (Refused.Text = '') and
        not OriginAllowed(Headers, FAcceptOptions.AllowedOrigins, Origin) then
      Refused := Refusal(THttpStatus.Forbidden, 'the origin `' + Origin + '` is not allowed');
    if (Refused.Text = '') and OffersTicketsTwice(Headers) then
      Refused := Refusal(THttpStatus.BadRequest, TicketsText);
  end;
  var Identity := '';
  if (Refused.Text = '') and not Authorize(Inner, Request, Identity) then
    Refused := Refusal(THttpStatus.Unauthorized, UnauthorizedText);
  if Refused.Text <> '' then
  begin
    WriteRefusal(Inner, Refused.Status, Refused.Text, Request.Method);
    raise EWebSocketHandshakeError.Create(
      Format('refused the WebSocket handshake with %d: %s', [Refused.Status, Refused.Text]),
      Refused.Status,
      nil
    );
  end;
  // An empty body (Content-Length: 0) is read past.
  if Headers.Contains('Content-Length') then
    Reader.DiscardBody(Reader.OpenRequestBody(Request));
  var Subprotocol := ChooseSubprotocol(Headers, FAcceptOptions.Subprotocols);
  var Answer := THttpResponseHead.Create;
  Answer.StatusCode := THttpStatus.SwitchingProtocols;
  Answer.Headers.Add('Connection', 'Upgrade');
  Answer.Headers.Add('Upgrade', 'websocket');
  Answer.Headers.Add('Sec-WebSocket-Accept', AcceptValue(Trim(Headers.Value('Sec-WebSocket-Key'))));
  if Subprotocol <> '' then
    Answer.Headers.Add('Sec-WebSocket-Protocol', Subprotocol);
  THttpWriter.Create(Inner).WriteResponseHead(Answer, 0, Request.Method).Close;
  var Ws := TWebSocket.CreateServer(Inner, FAcceptOptions.WebSocket);
  Ws.FSubprotocol := VisibleSubprotocol(Subprotocol);
  Ws.FIdentity := Identity;
  // The first frames may have come with the head of the request.
  Ws.TakeBytes(Reader.TakeBuffered);
  FSocket := Ws;
end;

// Makes the server's opening handshake if it is still to make. Any failure (a refusal, the
// stream, a time limit) ends the connection and breaks the stream.
procedure TWebSocketStream.Open;
begin
  if FInner = nil then
  begin
    if FSocket = nil then
      raise EStreamError.Create(BrokenStreamText);
    Exit;
  end;
  FHandshakeLock.Acquire;
  try
    if FInner <> nil then
    begin
      // Close may close FInner meanwhile (the handshake then fails); it stays set until here.
      var Inner := FInner;
      try
        AcceptHandshake(Inner);
      except
        FInner := nil;
        MarkBroken;
        try
          Inner.Close;
        except
          on E: ESocketError do
          begin
          end;
          on E: EStreamError do
          begin
          end;
        end;
        raise;
      end;
      FInner := nil;
    end;
  finally
    FHandshakeLock.Release;
  end;
  // Another task's handshake failed while this one waited
  if FSocket = nil then
    raise EStreamError.Create(BrokenStreamText);
end;

function TWebSocketStream.ReadCore(var Buffer: TBytes; Offset, Count: Integer): Integer;
begin
  Open;
  if Count = 0 then
    Exit(0);
  while FOffset >= Length(FMessage) do
  begin
    if FEnded then
      Exit(0);
    var Msg: TWebSocketMessage;
    try
      Msg := FSocket.Receive;
    except
      // The closing handshake (of the peer, of Close, or ended by CloseTimeout) ends the bytes
      on E: EWebSocketClosed do
      begin
        FEnded := True;
        Exit(0);
      end;
    end;
    if Msg.MessageType = TWebSocketMessageType.Text then
    begin
      FSocket.Refuse(TWebSocketCloseCode.UnsupportedData);
      raise EStreamError.Create('the WebSocket stream received a text message');
    end;
    // An empty message carries no bytes: the next one is read.
    FMessage := Msg.Data;
    FOffset := 0;
  end;
  Result := Min(Count, Length(FMessage) - FOffset);
  BytesCopy(Buffer, Offset, FMessage, FOffset, Result);
  FOffset := FOffset + Result;
  if FOffset = Length(FMessage) then
  begin
    FMessage := nil;
    FOffset := 0;
  end;
end;

// Sends the bytes as binary messages of at most MaxMessageSize each, so that a peer with the same
// settings takes them.
function TWebSocketStream.WriteCore(const Buffer: TBytes; Offset, Count: Integer): Integer;
begin
  Open;
  var Limit := FSocket.FOptions.MaxMessageSize;
  var Done := 0;
  while Done < Count do
  begin
    var Part := Min(Limit, Count - Done);
    FSocket.SendBinary(Copy(Buffer, Offset + Done, Part));
    Done := Done + Part;
  end;
  Result := Count;
end;

procedure TWebSocketStream.CloseCore;
begin
  // A stream of TWebSocketListener whose handshake is still to make (or under way, which then
  // fails): no WebSocket to close
  if FInner <> nil then
  begin
    FInner.Close;
    Exit;
  end;
  if FSocket = nil then
    Exit;
  if FDestroying then
  begin
    // Releasing the WebSocket ends its connection without a close frame, unless it is held
    // elsewhere.
    FSocket := nil;
    Exit;
  end;
  FSocket.Close(TWebSocketCloseCode.NormalClosure);
end;

{ TWebSocketDialer }

constructor TWebSocketDialer.Create(const Inner: IStreamDialer; const Url: string);
begin
  inherited Create;
  Setup(Inner, Url, TWebSocketClientOptions.Default);
end;

constructor TWebSocketDialer.Create(
  const Inner: IStreamDialer;
  const Url: string;
  const Options: TWebSocketClientOptions
);
begin
  inherited Create;
  Setup(Inner, Url, Options);
end;

procedure TWebSocketDialer.Setup(
  const Inner: IStreamDialer;
  const Url: string;
  const Options: TWebSocketClientOptions
);
begin
  if Inner = nil then
    raise EArgumentNilException.Create('TWebSocketDialer.Create: the inner dialer is nil');
  FTarget := WebSocketTarget('TWebSocketDialer.Create', Url);
  CheckClientOptions(Options, FTarget);
  FInner := Inner;
  FUrl := Url;
  FOptions := Options;
end;

// Connects through the inner dialer (which makes TLS for wss://) and makes the opening
// handshake; Options.Tls and Options.Proxy are not used.
function TWebSocketDialer.Handshake: TIOStream;
begin
  // The host's WebSocket client makes the connection itself: the inner dialer is not used
  // (README.md 12)
  if Puy.Net.WebSocket.Native.BrowserAvailable(FUrl) then
  begin
    CheckBrowserOptions('TWebSocketDialer.Dial', FUrl, FTarget, FOptions, False);
    Exit(TWebSocketStream.Create(TWebSocket.ConnectBrowser(FUrl, FTarget, FOptions)));
  end;
  var Stream := FInner.Dial;
  try
    Result := TWebSocketStream.Create(TWebSocket.ClientHandshake(Stream, FTarget, FOptions));
  except
    Stream.Close;
    raise;
  end;
end;

function TWebSocketDialer.DialCore: TIOStream;
begin
  if FOptions.HandshakeTimeout = -1 then
    Exit(Handshake);
  Result := TTask.WithTimeout<TIOStream>(
    Cardinal(FOptions.HandshakeTimeout),
    function: TIOStream
    begin
      Result := Handshake;
    end
  );
end;

// The timeout covers the inner dial and the handshake together, as HandshakeTimeout does; the
// one that passes first wins.
function TWebSocketDialer.Dial(Timeout: Integer): TIOStream;
begin
  if Timeout < -1 then
    raise EArgumentOutOfRangeException.Create(
      'TWebSocketDialer.Dial: the timeout must be -1 or more'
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

function TWebSocketDialer.Address: string;
begin
  Result := FUrl;
end;

{ TWebSocketListener }

constructor TWebSocketListener.Create(const Inner: IStreamListener; const Path: string);
begin
  inherited Create;
  Setup(Inner, Path, TWebSocketAcceptOptions.Default);
end;

constructor TWebSocketListener.Create(
  const Inner: IStreamListener;
  const Path: string;
  const Options: TWebSocketAcceptOptions
);
begin
  inherited Create;
  Setup(Inner, Path, Options);
end;

procedure TWebSocketListener.Setup(
  const Inner: IStreamListener;
  const Path: string;
  const Options: TWebSocketAcceptOptions
);
begin
  if Inner = nil then
    raise EArgumentNilException.Create('TWebSocketListener.Create: the inner listener is nil');
  if Copy(Path, 1, 1) <> '/' then
    raise EArgumentException.Create(
      'TWebSocketListener.Create: the path `' + Path + '` must start with /'
    );
  if LastDelimiter('?#', Path) > 0 then
    raise EArgumentException.Create(
      'TWebSocketListener.Create: the path `' + Path + '` must not have a query or a fragment'
    );
  CheckAcceptOptions(Options);
  FInner := Inner;
  FPath := Path;
  FOptions := Options;
end;

// The handshake waits for the first Read or Write of the stream, so that a slow peer does not
// hold up the loop that accepts.
function TWebSocketListener.AcceptStream(Timeout: Integer): TIOStream;
begin
  Result := TWebSocketStream.CreateAccepted(FInner.AcceptStream(Timeout), FPath, FOptions);
end;

procedure TWebSocketListener.Close;
begin
  FInner.Close;
end;

// ws://host:port/path over TCP, wss:// over TLS over TCP, ws+<inner><path> otherwise.
function TWebSocketListener.Address: string;
begin
  var Inner := FInner.Address;
  if Copy(Inner, 1, 6) = 'tcp://' then
    Result := 'ws://' + Copy(Inner, 7, MaxInt) + FPath
  else if Copy(Inner, 1, 6) = 'tls://' then
    Result := 'wss://' + Copy(Inner, 7, MaxInt) + FPath
  else
    Result := 'ws+' + Inner + FPath;
end;
