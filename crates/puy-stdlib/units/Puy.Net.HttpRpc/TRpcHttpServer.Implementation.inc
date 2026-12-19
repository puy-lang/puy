// ===== The HTTP entry (docs/spec/stdlib/Puy.IO.Rpc/Http.md 4, 5) =====

const
  RpcContentType = 'application/cbor';
  RpcClientHeader = 'Puy-Rpc-Client';
  RpcPollMethod = 'rpc.poll';

  DefaultMaxBatchEvents = 100;
  DefaultMaxRequestSize = 16777216;

type
  // The body of an rpc.poll request (Http.md 5.4)
  [SerialOmitDefaultAttribute]
  TRpcPollRequest = record
    [SerialNameAttribute('after')]
    After: UInt64;
    // Read and not used: this version answers at once
    [SerialNameAttribute('wait')]
    Wait: Int64;
  end;

  // An event in the answer of rpc.poll: a notification's envelope with its number
  [SerialOmitDefaultAttribute]
  TRpcPollEvent = record
    [SerialNameAttribute('kind')]
    Kind: Integer;
    [SerialNameAttribute('method')]
    Method: string;
    [SerialNameAttribute('body')]
    Body: TBytes;
    [SerialNameAttribute('seq')]
    Seq: UInt64;
  end;

  // The body of the answer to rpc.poll
  [SerialOmitDefaultAttribute]
  TRpcPollAnswer = record
    [SerialNameAttribute('client')]
    Client: string;
    [SerialNameAttribute('events')]
    Events: TArray<TRpcPollEvent>;
    [SerialNameAttribute('missed')]
    Missed: Boolean;
    [SerialNameAttribute('more')]
    More: Boolean;
  end;

  // The side of an HTTP client: notifications go to its queue (Http.md 3.2).
  TRpcHttpPeer = class(TRpcPeer)
  private
    FQueue: IRpcEventQueue;
    FIdentity: string;
    FClientId: string;
    // Whether FClientId is known to be live, or '' (checked at the first read of ClientId)
    FChecked: Boolean;
  protected
    function GetIdentity: string; override;
    function GetClientId: string; override;
    procedure PostNotification(const Name: string; const Body: TBytes); override;
  public
    constructor Create(
      const Queue: IRpcEventQueue;
      const Identity, ClientId: string;
      Checked: Boolean
    );
  end;

constructor TRpcHttpPeer.Create(
  const Queue: IRpcEventQueue;
  const Identity, ClientId: string;
  Checked: Boolean
);
begin
  inherited Create;
  FQueue := Queue;
  FIdentity := Identity;
  FClientId := ClientId;
  FChecked := Checked or (ClientId = '');
end;

function TRpcHttpPeer.GetIdentity: string;
begin
  Result := FIdentity;
end;

// An unknown client's ID reads as '' (Http.md 5.3).
function TRpcHttpPeer.GetClientId: string;
begin
  if not FChecked then
  begin
    var Live := False;
    for var Id in FQueue.Clients(FIdentity) do
      if Id = FClientId then
      begin
        Live := True;
        Break;
      end;
    if not Live then
      FClientId := '';
    FChecked := True;
  end;
  Result := FClientId;
end;

procedure TRpcHttpPeer.PostNotification(const Name: string; const Body: TBytes);
begin
  if (FClientId = '') or not FQueue.Push(FIdentity, FClientId, Name, Body) then
    raise ERemoteError.Create(TRemoteErrorKind.Disconnected, 'the client is gone');
end;

{ TRpcHttpServerOptions }

// Default(TRpcHttpServerOptions), where the name Default means the class function.
function ZeroRpcHttpServerOptions: TRpcHttpServerOptions;
begin
  Result := Default(TRpcHttpServerOptions);
end;

class function TRpcHttpServerOptions.Default: TRpcHttpServerOptions;
begin
  Result := ZeroRpcHttpServerOptions;
  Result.MaxBatchEvents := DefaultMaxBatchEvents;
  Result.MaxRequestSize := DefaultMaxRequestSize;
  Result.SendStackTraces := False;
end;

{ TRpcHttpServer }

constructor TRpcHttpServer.Create(const Handlers: TRpcHandlers);
begin
  inherited Create;
  Setup(Handlers, TRpcHttpServerOptions.Default);
end;

constructor TRpcHttpServer.Create(
  const Handlers: TRpcHandlers;
  const Options: TRpcHttpServerOptions
);
begin
  inherited Create;
  Setup(Handlers, Options);
end;

procedure TRpcHttpServer.Setup(const Handlers: TRpcHandlers; const Options: TRpcHttpServerOptions);
begin
  if Handlers = nil then
    raise EArgumentNilException.Create('TRpcHttpServer.Create: the handlers are nil');
  if Options.MaxBatchEvents < 1 then
    raise EArgumentOutOfRangeException.CreateFmt(
      'TRpcHttpServer.Create: MaxBatchEvents %d is less than 1',
      [Options.MaxBatchEvents]
    );
  if Options.MaxRequestSize < 1 then
    raise EArgumentOutOfRangeException.CreateFmt(
      'TRpcHttpServer.Create: MaxRequestSize %d is less than 1',
      [Options.MaxRequestSize]
    );
  FHandlers := Handlers;
  FOptions := Options;
  FQueue := Options.Queue;
  if FQueue = nil then
    FQueue := TRpcMemoryEventQueue.Create;
end;

// Whether the media type of Content-Type is application/cbor (parameters and case aside).
function IsCborContent(const Headers: THttpHeaders): Boolean;
begin
  var Value := Headers.Value('Content-Type');
  var Semicolon := Pos(';', Value);
  if Semicolon > 0 then
    Value := Copy(Value, 1, Semicolon - 1);
  Result := SameText(Trim(Value), RpcContentType);
end;

// The body, or False when it is longer than MaxRequestSize.
function TRpcHttpServer.ReadBody(const Request: THttpServerRequest; out Body: TBytes): Boolean;
begin
  var Limit := FOptions.MaxRequestSize;
  var Count := 0;
  var Chunk: TBytes;
  SetLength(Chunk, 16384);
  Body := nil;
  while True do
  begin
    var N := Request.Body.Read(Chunk, 0, Length(Chunk));
    if N <= 0 then
      Break;
    if N > Limit - Count then
      Exit(False);
    if Count + N > Length(Body) then
    begin
      // Doubles the room, but never past the limit (Count + N <= Limit here)
      var Room := 2 * Int64(Count) + N;
      if Room > Limit then
        Room := Limit;
      SetLength(Body, Integer(Room));
    end;
    BytesCopy(Body, Count, Chunk, 0, N);
    Count := Count + N;
  end;
  SetLength(Body, Count);
  Result := True;
end;

function CborResponse(const Env: TRpcEnvelope): THttpServerResponse;
begin
  Result := THttpServerResponse.Bytes(
    TCbor.Serialize<TRpcEnvelope>(Env),
    RpcContentType,
    THttpStatus.OK
  );
end;

function TRpcHttpServer.Handle(const Request: THttpServerRequest): THttpServerResponse;
var
  Env: TRpcEnvelope;
  Body: TBytes;
begin
  if Request = nil then
    raise EArgumentNilException.Create('TRpcHttpServer.Handle: the request is nil');
  if Request.Method <> 'POST' then
    Exit(
      THttpServerResponse.Text('the method must be POST', THttpStatus.MethodNotAllowed).WithHeader(
        'Allow',
        'POST'
      )
    );
  if not IsCborContent(Request.Headers) then
    Exit(
      THttpServerResponse.Text(
        'the content type must be ' + RpcContentType,
        THttpStatus.UnsupportedMediaType
      )
    );
  if not ReadBody(Request, Body) then
    Exit(
      THttpServerResponse.Text(
        Format('the request is longer than %d bytes', [FOptions.MaxRequestSize]),
        THttpStatus.ContentTooLarge
      )
    );
  // An exception of Authorize goes to the server as the handler's (Http.md 4.1)
  var Identity := '';
  if Assigned(FOptions.Authorize) and not FOptions.Authorize(Request, Identity) then
    Exit(THttpServerResponse.Text('unauthorized', THttpStatus.Unauthorized));
  try
    Env := TCbor.Deserialize<TRpcEnvelope>(Body);
  except
    on E: ESerializationError do
      Exit(
        THttpServerResponse.Text(
          'the request is not an envelope of TRpcEndpoint: ' + E.Message,
          THttpStatus.BadRequest
        )
      );
  end;
  if (Env.Kind <> RpcKindRequest) and (Env.Kind <> RpcKindNotification) then
    Exit(
      THttpServerResponse.Text(
        Format('the envelope of kind %d is neither a request nor a notification', [Env.Kind]),
        THttpStatus.BadRequest
      )
    );
  var ClientId := Request.Headers.Value(RpcClientHeader);
  if Env.Method = RpcPollMethod then
  begin
    if Env.Kind = RpcKindNotification then
      Exit(THttpServerResponse.Empty(THttpStatus.NoContent));
    Exit(Poll(Env, Identity, ClientId));
  end;
  var Answer := RpcAnswer(
    FHandlers,
    Env,
    Identity,
    TRpcHttpPeer.Create(FQueue, Identity, ClientId, False),
    FOptions.SendStackTraces
  );
  if Env.Kind = RpcKindNotification then
    Exit(THttpServerResponse.Empty(THttpStatus.NoContent));
  Result := CborResponse(Answer);
end;

// rpc.poll (Http.md 5.4): takes the client's events, giving a new ID to a new client.
function TRpcHttpServer.Poll(
  const Env: TRpcEnvelope;
  const Identity, ClientId: string
): THttpServerResponse;
var
  Request: TRpcPollRequest;
  Batch: TRpcEventBatch;
begin
  try
    Request := TCbor.Deserialize<TRpcPollRequest>(Env.Body);
  except
    on E: ESerializationError do
      Exit(CborResponse(RpcUnreadable(RpcPollMethod, E.Message)));
  end;
  // One more than the limit tells whether more are left
  var Wanted := FOptions.MaxBatchEvents;
  if Wanted < High(Integer) then
    Inc(Wanted);
  try
    Batch := FQueue.Take(Identity, ClientId, Request.After, Wanted);
  except
    on E: ERpcQueueFull do
      Exit(
        THttpServerResponse.Text(E.Message, THttpStatus.ServiceUnavailable).WithHeader(
          'Retry-After',
          '1'
        )
      );
  end;
  var Answer := Default(TRpcPollAnswer);
  Answer.Client := Batch.ClientId;
  Answer.Missed := Batch.Missed;
  var Count := Length(Batch.Events);
  if Count > FOptions.MaxBatchEvents then
  begin
    Count := FOptions.MaxBatchEvents;
    Answer.More := True;
  end;
  SetLength(Answer.Events, Count);
  for var I := 0 to Count - 1 do
  begin
    Answer.Events[I].Kind := RpcKindNotification;
    Answer.Events[I].Method := Batch.Events[I].Method;
    Answer.Events[I].Body := Batch.Events[I].Body;
    Answer.Events[I].Seq := Batch.Events[I].Seq;
  end;
  var Reply := Default(TRpcEnvelope);
  Reply.Kind := RpcKindResponse;
  Reply.Body := TCbor.Serialize<TRpcPollAnswer>(Answer);
  Result := CborResponse(Reply);
end;

function TRpcHttpServer.Peer(const Identity, ClientId: string): TRpcPeer;
begin
  Result := TRpcHttpPeer.Create(FQueue, Identity, ClientId, False);
end;

function TRpcHttpServer.Peers(const Identity: string): TArray<TRpcPeer>;
begin
  var Ids := FQueue.Clients(Identity);
  SetLength(Result, Length(Ids));
  for var I := 0 to High(Ids) do
    Result[I] := TRpcHttpPeer.Create(FQueue, Identity, Ids[I], True);
end;
