// ===== The HTTP client (docs/spec/stdlib/Puy.IO.Rpc/Http.md 7) =====

// Whether Url is an absolute http:// or https:// URL with a host.
function IsHttpUrl(const Url: string): Boolean;
begin
  try
    var Parsed := TURI.Create(Url);
    Result := ((Parsed.Scheme = 'http') or (Parsed.Scheme = 'https')) and (Parsed.Host <> '');
  except
    on E: EArgumentException do
      Result := False;
  end;
end;

// Whether the status is one of the answers (200, 204); another is a failure (Http.md 7.2).
function IsAnswered(Status: Integer): Boolean;
begin
  Result := (Status = THttpStatus.OK) or (Status = THttpStatus.NoContent);
end;

// The failure of a status other than 200 and 204 (Http.md 7.2).
function StatusError(Status: Integer): ERemoteError;
begin
  var Kind := TRemoteErrorKind.Disconnected;
  if (Status = THttpStatus.Unauthorized) or (Status = THttpStatus.Forbidden) then
    Kind := TRemoteErrorKind.Unauthorized;
  Result := ERemoteError.Create(Kind, Format('the server answered with HTTP %d', [Status]));
end;

// The failure of an answer that is not an envelope of a response or an error.
function NotAnEnvelope(const Reason: string): ERemoteError;
begin
  Result := ERemoteError.Create(
    TRemoteErrorKind.Disconnected,
    'the server sent a response that is not of TRpcEndpoint: ' + Reason
  );
end;

// The response or error envelope in the body of an answer with 200 or 204.
function AnswerOf(const Response: IHTTPResponse): TRpcEnvelope;
begin
  if Response.StatusCode = THttpStatus.NoContent then
    raise NotAnEnvelope('the answer to a request has no body (HTTP 204)');
  try
    Result := TCbor.Deserialize<TRpcEnvelope>(Response.ContentAsBytes);
  except
    on E: ESerializationError do
      raise NotAnEnvelope(E.Message);
  end;
  if (Result.Kind <> RpcKindResponse) and (Result.Kind <> RpcKindError) then
    raise NotAnEnvelope(
      Format('the envelope of kind %d is neither a response nor an error', [Result.Kind])
    );
end;

// The milliseconds Retry-After asks to wait: seconds, or an HTTP-date from now; 0 when it is
// absent, cannot be read or is in the past.
function RetryAfterOf(const Value: string): Int64;
const
  // Longer waits are cut to about 23 days (within an Integer of milliseconds)
  MaxSeconds = 2000000;
begin
  Result := 0;
  var Text := Trim(Value);
  if Text = '' then
    Exit;
  var Seconds: Int64 := 0;
  var IsNumber := True;
  for var C in Text do
    if (C < '0') or (C > '9') then
      IsNumber := False
    else if Seconds <= MaxSeconds then
      Seconds := Seconds * 10 + Ord(C) - Ord('0');
  if not IsNumber then
  begin
    var At: Int64;
    if not TCapabilities.Clock or not TryParseHttpDate(Text, At) then
      Exit;
    Seconds := At - TInstant.Now.ToUnixSeconds;
    if Seconds <= 0 then
      Exit;
  end;
  if Seconds > MaxSeconds then
    Seconds := MaxSeconds;
  Result := Seconds * 1000;
end;

{ TRpcHttpClient }

constructor TRpcHttpClient.Create(const Url: string);
begin
  inherited Create;
  Setup(Url, nil, True);
end;

constructor TRpcHttpClient.Create(const Url: string; const Http: THTTPClient);
begin
  inherited Create;
  Setup(Url, Http, False);
end;

procedure TRpcHttpClient.Setup(const Url: string; const Http: THTTPClient; OwnsHttp: Boolean);
begin
  if not IsHttpUrl(Url) then
    raise EArgumentException.CreateFmt('TRpcHttpClient.Create: ''%s'' is not an HTTP URL', [Url]);
  if not OwnsHttp and (Http = nil) then
    raise EArgumentNilException.Create('TRpcHttpClient.Create: the HTTP client is nil');
  FUrl := Url;
  FOwnsHttp := OwnsHttp;
  if OwnsHttp then
    FHttp := THTTPClient.Create
  else
    FHttp := Http;
  FHeaders := THttpHeaders.Create;
  FEvents := TDictionary<string, TProc<TBytes>>.Create;
  FWake := TChannel<Boolean>.Create(1);
end;

destructor TRpcHttpClient.Destroy;
begin
  FEvents.Free;
  inherited;
end;

procedure TRpcHttpClient.CheckOpen(const Routine: string);
begin
  if FClosed then
    raise EInvalidOperation.CreateFmt('%s: the client is closed', [Routine]);
end;

// Waits, while Poll runs, for its first rpc.poll to be answered (Http.md 7.2), so that the
// server's handler has the client's ID.
procedure TRpcHttpClient.AwaitClientId;
begin
  if FClientId <> '' then
    Exit;
  // A task that has just started Poll runs at its first chance
  if (FClientId = '') and not FPolling then
    TTask.Yield;
  var First := FFirstPoll;
  if First <> nil then
    TTask.Select([First.Receiving]);
end;

// POSTs the envelope with the client's headers. Routine names the caller when the client was
// closed meanwhile.
function TRpcHttpClient.Post(const Routine: string; const Env: TRpcEnvelope): IHTTPResponse;
begin
  // Close lets go of the client's own THTTPClient; a request under way keeps it
  var Http := FHttp;
  // Close may have come while waiting for the first poll
  CheckOpen(Routine);
  var Headers := THttpHeaders.Create;
  for var Header in FHeaders do
    Headers.Add(Header.Name, Header.Value);
  Headers.SetValue('Content-Type', RpcContentType);
  if FClientId <> '' then
    Headers.SetValue(RpcClientHeader, FClientId)
  else
    Headers.Remove(RpcClientHeader);
  Result := Http.Post(FUrl, TBytesStream.Create(TCbor.Serialize<TRpcEnvelope>(Env)), Headers);
end;

function TRpcHttpClient.Exchange(const Name: string; const Body: TBytes): TBytes;
begin
  CheckOpen('TRpcHttpClient.Call');
  AwaitClientId;
  var Response := Post('TRpcHttpClient.Call', RpcRequest(Name, Body));
  var Status := Response.StatusCode;
  if not IsAnswered(Status) then
    raise StatusError(Status);
  var Answer := AnswerOf(Response);
  if Answer.Kind = RpcKindError then
    raise RpcRemoteError(Answer);
  Result := Answer.Body;
end;

function TRpcHttpClient.Call<TReq, TRes>(const Name: string; const Request: TReq): TRes;
begin
  RpcCheckName('TRpcHttpClient.Call', Name);
  Result := TCbor.Deserialize<TRes>(Exchange(Name, TCbor.Serialize<TReq>(Request)));
end;

procedure TRpcHttpClient.PostNotification(const Name: string; const Body: TBytes);
begin
  CheckOpen('TRpcHttpClient.Notify');
  AwaitClientId;
  var Env := Default(TRpcEnvelope);
  Env.Kind := RpcKindNotification;
  Env.Method := Name;
  Env.Body := Body;
  // 200 is a success too, its body not read (a server may answer with an empty response)
  var Status := Post('TRpcHttpClient.Notify', Env).StatusCode;
  if not IsAnswered(Status) then
    raise StatusError(Status);
end;

procedure TRpcHttpClient.Notify<TReq>(const Name: string; const Request: TReq);
begin
  RpcCheckName('TRpcHttpClient.Notify', Name);
  PostNotification(Name, TCbor.Serialize<TReq>(Request));
end;

procedure TRpcHttpClient.OnEvent<T>(const Name: string; const Handler: TProc<T>);
begin
  CheckOpen('TRpcHttpClient.OnEvent');
  RpcCheckRegistration(
    'TRpcHttpClient.OnEvent',
    Name,
    Assigned(Handler),
    FEvents.ContainsKey(Name)
  );
  FEvents.Add(
    Name,
    procedure(Body: TBytes)
    begin
      Handler(TCbor.Deserialize<T>(Body));
    end
  );
end;

// A failure before the first answer releases Call and Notify first: OnPollError may call them.
procedure TRpcHttpClient.ReportPollError(const E: Exception);
begin
  ReleaseFirstPoll;
  if Assigned(FOnPollError) then
    FOnPollError(E);
end;

procedure TRpcHttpClient.ReleaseFirstPoll;
begin
  if (FFirstPoll <> nil) and not FFirstPoll.Closed then
    FFirstPoll.Close;
end;

// Calls the handler of an event and takes its number as handled: an event of no handler is
// dropped, and a body that does not make its T or a handler that fails goes to OnPollError.
procedure TRpcHttpClient.RunEvent(const Method: string; const Body: TBytes; Seq: UInt64);
var
  Handler: TProc<TBytes>;
begin
  if not FEvents.TryGetValue(Method, Handler) then
  begin
    FAfter := Seq;
    Exit;
  end;
  var Failure: Exception := nil;
  try
    Handler(Body);
  except
    on E: Exception do
      Failure := E;
  end;
  // A cancellation of Poll itself is not the handler's failure: it raises here again, and the
  // event is not handled
  if Failure <> nil then
    TTask.CheckCanceled;
  // Handled before OnPollError, which may raise: the event does not come again
  FAfter := Seq;
  if Failure <> nil then
    ReportPollError(Failure);
end;

// One rpc.poll (Http.md 7.3): False when it failed (or Close stopped it). More tells to poll
// again at once, RetryAfter the milliseconds the server asked to wait after a failure.
function TRpcHttpClient.PollOnce(out More: Boolean; out RetryAfter: Int64): Boolean;
var
  Response: IHTTPResponse;
  Failure: Exception;
  Env: TRpcEnvelope;
  Answer: TRpcPollAnswer;
begin
  More := False;
  RetryAfter := 0;
  Result := False;
  Response := nil;
  Failure := nil;
  var Request := Default(TRpcPollRequest);
  Request.After := FAfter;
  var Sent := RpcRequest(RpcPollMethod, TCbor.Serialize<TRpcPollRequest>(Request));
  // The request runs in a task of its own, so that Close can stop it
  TTask.Group(
    procedure(G: TTaskGroup)
    begin
      var Fetch := G.Future(
        procedure
        begin
          try
            Response := Post('TRpcHttpClient.Poll', Sent);
          except
            on E: Exception do
              Failure := E;
          end;
        end
      );
      if TTask.Select([Fetch, FWake.Receiving]) = 1 then
        G.Cancel;
    end
  );
  if FClosed then
    Exit;
  if Failure <> nil then
  begin
    // A cancellation or deadline of Poll itself is not a failed poll: it raises here again
    TTask.CheckCanceled;
    ReportPollError(Failure);
    Exit;
  end;
  var Status := Response.StatusCode;
  if not IsAnswered(Status) then
  begin
    var Error := StatusError(Status);
    // Polling again does not mend it
    if Error.Kind = TRemoteErrorKind.Unauthorized then
      raise Error;
    RetryAfter := RetryAfterOf(Response.HeaderValue('Retry-After'));
    ReportPollError(Error);
    Exit;
  end;
  try
    Env := AnswerOf(Response);
    if Env.Kind = RpcKindError then
      raise RpcRemoteError(Env);
    try
      Answer := TCbor.Deserialize<TRpcPollAnswer>(Env.Body);
    except
      on E: ESerializationError do
        raise NotAnEnvelope('the answer to ''rpc.poll'' cannot be read: ' + E.Message);
    end;
  except
    on E: ERemoteError do
    begin
      ReportPollError(E);
      Exit;
    end;
  end;
  Result := True;
  // A new ID starts the numbers again
  if Answer.Client <> FClientId then
  begin
    FClientId := Answer.Client;
    FAfter := 0;
  end;
  ReleaseFirstPoll;
  if Answer.Missed and Assigned(FOnMissed) then
    FOnMissed();
  // In the order of the numbers, should a server send them otherwise
  var Events := Answer.Events;
  for var I := 1 to High(Events) do
  begin
    var Event := Events[I];
    var J := I - 1;
    while (J >= 0) and (Events[J].Seq > Event.Seq) do
    begin
      Events[J + 1] := Events[J];
      Dec(J);
    end;
    Events[J + 1] := Event;
  end;
  for var Event in Events do
  begin
    if FClosed then
      Exit;
    // Sent again: handled already
    if Event.Seq <= FAfter then
      Continue;
    RunEvent(Event.Method, Event.Body, Event.Seq);
  end;
  More := Answer.More;
end;

procedure TRpcHttpClient.Poll(Interval: Integer; Jitter: Integer);
begin
  CheckOpen('TRpcHttpClient.Poll');
  if Interval < 1 then
    raise EArgumentOutOfRangeException.CreateFmt(
      'TRpcHttpClient.Poll: Interval %d is less than 1',
      [Interval]
    );
  if Jitter < 0 then
    raise EArgumentOutOfRangeException.CreateFmt(
      'TRpcHttpClient.Poll: Jitter %d is less than 0',
      [Jitter]
    );
  if FPolling then
    raise EInvalidOperation.Create('TRpcHttpClient.Poll: Poll is already running');
  FPolling := True;
  FFirstPoll := TChannel<Boolean>.Create(1);
  try
    while not FClosed do
    begin
      var More := False;
      var RetryAfter: Int64 := 0;
      var Answered := PollOnce(More, RetryAfter);
      ReleaseFirstPoll;
      if FClosed then
        Break;
      if Answered and More then
        Continue;
      var Wait: Int64 := Interval;
      if Jitter > 0 then
        Wait := Wait + Random(Int64(Jitter) + 1);
      if RetryAfter > Wait then
        Wait := RetryAfter;
      if Wait > High(Integer) then
        Wait := High(Integer);
      TTask.Select([FWake.Receiving, TTask.After(Cardinal(Wait))]);
    end;
  finally
    FPolling := False;
    ReleaseFirstPoll;
    FFirstPoll := nil;
  end;
end;

// After Close, nothing is called: an assignment is dropped, so that it holds nothing.
procedure TRpcHttpClient.SetOnMissed(const Value: TProc);
begin
  if not FClosed then
    FOnMissed := Value;
end;

procedure TRpcHttpClient.SetOnPollError(const Value: TProc<Exception>);
begin
  if not FClosed then
    FOnPollError := Value;
end;

procedure TRpcHttpClient.Close;
begin
  if FClosed then
    Exit;
  FClosed := True;
  FWake.Close;
  if FOwnsHttp then
    FHttp := nil;
  // Nothing is called any more: a handler that holds the client keeps it alive no longer
  FEvents.Clear;
  FOnMissed := nil;
  FOnPollError := nil;
end;
