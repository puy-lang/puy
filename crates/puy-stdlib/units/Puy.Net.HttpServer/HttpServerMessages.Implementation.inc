procedure CheckResponseStatus(Status: Integer);
begin
  if (Status < 200) or (Status > 599) then
    raise EArgumentOutOfRangeException.Create(
      'the HTTP status code ' + IntToStr(Status) +
          ' is not in 200..599'
    );
end;

// The parts of a request target (README.md 4.3): the decoded path and the query; False for a
// target the server does not take.
function TargetParts(const Head: THttpRequestHead; out Path, Query: string): Boolean;
begin
  Path := '';
  Query := '';
  var Target := Head.Target;
  var Raw: string;
  if Target = '*' then
  begin
    Path := '*';
    Query := '';
    Exit(Head.Method = 'OPTIONS');
  end;
  if (Target <> '') and (Target[1] = '/') then
  begin
    var Mark := Pos('?', Target);
    if Mark = 0 then
    begin
      Raw := Target;
      Query := '';
    end
    else
    begin
      Raw := Copy(Target, 1, Mark - 1);
      Query := Copy(Target, Mark + 1, Length(Target));
    end;
  end
  else if StartsText('http://', Target) or StartsText('https://', Target) then
  begin
    try
      var URI := TURI.Create(Target);
      Raw := URI.Path;
      Query := URI.Query;
    except
      on EArgumentException do
        Exit(False);
    end;
    if Raw = '' then
      Raw := '/';
  end
  else
    Exit(False);
  try
    Path := TURI.URLDecode(Raw);
  except
    on EArgumentException do
      Exit(False);
  end;
  Result := True;
end;

function TargetErrorText(const Target: string): string;
begin
  Result := 'the HTTP request target `' + Target + '` is not supported';
end;

// The local or remote end point of a TCP connection; Default for another stream, and for a
// connection reset at once, which may have no address left (it fails at its first read).
function SocketEndPoint(const Connection: TStream; Remote: Boolean): TIPEndPoint;
begin
  Result := Default(TIPEndPoint);
  if not (Connection is TTcpClient) then
    Exit;
  try
    if Remote then
      Result := TTcpClient(Connection).RemoteEndPoint
    else
      Result := TTcpClient(Connection).LocalEndPoint;
  except
    on ESocketError do
      Result := Default(TIPEndPoint);
  end;
end;

{ THttpServerRequest }

constructor THttpServerRequest.Create(
  const Head: THttpRequestHead;
  const Path, Query: string;
  const Body: TStream;
  const Remote, Local: TIPEndPoint;
  IsTls: Boolean;
  const Id: string
);
begin
  inherited Create;
  FHead := Head;
  FPath := Path;
  FQuery := Query;
  FBody := Body;
  FRemote := Remote;
  FLocal := Local;
  FIsTls := IsTls;
  FId := Id;
end;

constructor THttpServerRequest.CreateFromHead(
  const Head: THttpRequestHead;
  const Connection: TStream
);
begin
  var Path: string;
  var Query: string;
  if not TargetParts(Head, Path, Query) then
    raise EHttpProtocolError.Create(TargetErrorText(Head.Target), THttpStatus.BadRequest);
  inherited Create;
  FHead := Head;
  FPath := Path;
  FQuery := Query;
  FBody := TBytesStream.Create(nil);
  FRemote := SocketEndPoint(Connection, True);
  FLocal := SocketEndPoint(Connection, False);
  FIsTls := Connection is TTlsStream;
  FId := '';
end;

function THttpServerRequest.GetMethod: string;
begin
  Result := FHead.Method;
end;

function THttpServerRequest.GetTarget: string;
begin
  Result := FHead.Target;
end;

function THttpServerRequest.GetVersion: THttpVersion;
begin
  Result := FHead.Version;
end;

function THttpServerRequest.GetHeaders: THttpHeaders;
begin
  Result := FHead.Headers;
end;

// The values of the pairs named Name in the query (application/x-www-form-urlencoded), in
// order; a pair whose name or value has a malformed percent-encoding is skipped.
function THttpServerRequest.QueryParams(const Name: string): TArray<string>;
begin
  Result := nil;
  var Start := 1;
  while Start <= Length(FQuery) + 1 do
  begin
    var Stop := PosEx('&', FQuery, Start);
    if Stop = 0 then
      Stop := Length(FQuery) + 1;
    var Pair := Copy(FQuery, Start, Stop - Start);
    Start := Stop + 1;
    if Pair = '' then
      Continue;
    var Equals := Pos('=', Pair);
    var RawName := Pair;
    var RawValue := '';
    if Equals > 0 then
    begin
      RawName := Copy(Pair, 1, Equals - 1);
      RawValue := Copy(Pair, Equals + 1, Length(Pair));
    end;
    var Key: string;
    var Value: string;
    try
      Key := TURI.URLDecode(RawName, True);
      Value := TURI.URLDecode(RawValue, True);
    except
      on EArgumentException do
        Continue;
    end;
    if Key = Name then
      Result := Result + [Value];
  end;
end;

// The value of the first pair named Name in the query ('' if none).
function THttpServerRequest.QueryParam(const Name: string): string;
begin
  var Values := QueryParams(Name);
  if Length(Values) = 0 then
    Exit('');
  Result := Values[0];
end;

// Whether C is the space or the tab that may surround the parts of a header (RFC 9110 5.6.3).
function IsHttpWhitespace(C: Char): Boolean;
begin
  Result := (C = ' ') or (C = #9);
end;

function TrimHttpWhitespace(const S: string): string;
begin
  var First := 1;
  var Last := Length(S);
  while (First <= Last) and IsHttpWhitespace(S[First]) do
    Inc(First);
  while (Last >= First) and IsHttpWhitespace(S[Last]) do
    Dec(Last);
  Result := Copy(S, First, Last - First + 1);
end;

// The pairs of each Cookie header are split at ; and at their first =; names are compared with
// case, and values are returned as sent (no quotes removed, nothing decoded).
function THttpServerRequest.Cookie(const Name: string): string;
begin
  for var Header in Headers.Values('Cookie') do
    for var Pair in Header.Split([';']) do
    begin
      var Equals := Pos('=', Pair);
      if Equals = 0 then
        Continue;
      if TrimHttpWhitespace(Copy(Pair, 1, Equals - 1)) = Name then
        Exit(TrimHttpWhitespace(Copy(Pair, Equals + 1, Length(Pair))));
    end;
  Result := '';
end;

// The one Authorization header whose scheme is Bearer (case ignored), followed by whitespace and
// the credentials; '' if there is none, more than one, or no credentials.
function THttpServerRequest.BearerToken: string;
begin
  Result := '';
  var Values := Headers.Values('Authorization');
  if Length(Values) <> 1 then
    Exit;
  var Value := TrimHttpWhitespace(Values[0]);
  const Scheme = 'Bearer';
  if (Length(Value) <= Length(Scheme)) or
      not SameText(Copy(Value, 1, Length(Scheme)), Scheme) or
      not IsHttpWhitespace(Value[Length(Scheme) + 1]) then
    Exit;
  Result := TrimHttpWhitespace(Copy(Value, Length(Scheme) + 1, Length(Value)));
end;

function THttpServerRequest.ContentAsBytes: TBytes;
begin
  Result := nil;
  var Count := 0;
  var Chunk: TBytes;
  SetLength(Chunk, 16384);
  var N := FBody.Read(Chunk, 0, Length(Chunk));
  while N > 0 do
  begin
    if Count + N > Length(Result) then
      SetLength(Result, Max(Count + N, 2 * Length(Result)));
    BytesCopy(Result, Count, Chunk, 0, N);
    Count := Count + N;
    N := FBody.Read(Chunk, 0, Length(Chunk));
  end;
  SetLength(Result, Count);
end;

function THttpServerRequest.ContentAsString(const Encoding: TEncoding): string;
begin
  var Bytes := ContentAsBytes;
  if Encoding = nil then
    Result := TEncoding.UTF8.GetString(Bytes)
  else
    Result := Encoding.GetString(Bytes);
end;

{ THttpServerResponse }

constructor THttpServerResponse.Create(Status: Integer; Kind: TBodyKind; const ContentType: string);
begin
  inherited Create;
  CheckResponseStatus(Status);
  FStatus := Status;
  FKind := Kind;
  FHeaders := THttpHeaders.Create;
  if ContentType <> '' then
    FHeaders.SetValue('Content-Type', ContentType);
end;

procedure THttpServerResponse.SetStatus(Value: Integer);
begin
  if FKind = TBodyKind.Upgrade then
    raise EInvalidOperation.Create('THttpServerResponse.Status: an upgrade answers with 101');
  CheckResponseStatus(Value);
  FStatus := Value;
end;

class function THttpServerResponse.Text(const S: string; Status: Integer): THttpServerResponse;
begin
  Result := THttpServerResponse.Create(Status, TBodyKind.Bytes, 'text/plain; charset=utf-8');
  Result.FBytes := TEncoding.UTF8.GetBytes(S);
end;

class function THttpServerResponse.Html(const S: string; Status: Integer): THttpServerResponse;
begin
  Result := THttpServerResponse.Create(Status, TBodyKind.Bytes, 'text/html; charset=utf-8');
  Result.FBytes := TEncoding.UTF8.GetBytes(S);
end;

class function THttpServerResponse.Bytes(
  const B: TBytes;
  const ContentType: string;
  Status: Integer
): THttpServerResponse;
begin
  Result := THttpServerResponse.Create(Status, TBodyKind.Bytes, ContentType);
  Result.FBytes := B;
end;

class function THttpServerResponse.Stream(
  const S: TStream;
  const ContentType: string;
  Status: Integer
): THttpServerResponse;
begin
  if S = nil then
    raise EArgumentNilException.Create('THttpServerResponse.Stream: the stream is nil');
  Result := THttpServerResponse.Create(Status, TBodyKind.Stream, ContentType);
  Result.FStream := S;
end;

class function THttpServerResponse.Writer(
  const Write: TProc<TStream>;
  const ContentType: string;
  Status: Integer
): THttpServerResponse;
begin
  if not Assigned(Write) then
    raise EArgumentNilException.Create('THttpServerResponse.Writer: the procedure is nil');
  Result := THttpServerResponse.Create(Status, TBodyKind.Writer, ContentType);
  Result.FWriter := Write;
end;

class function THttpServerResponse.Empty(Status: Integer): THttpServerResponse;
begin
  Result := THttpServerResponse.Create(Status, TBodyKind.Empty, '');
end;

class function THttpServerResponse.Redirect(
  const Location: string;
  Status: Integer
): THttpServerResponse;
begin
  Result := THttpServerResponse.Create(Status, TBodyKind.Redirect, '');
  Result.FHeaders.SetValue('Location', Location);
end;

class function THttpServerResponse.Upgrade(
  const Protocol: string;
  const Run: TProc<THttpUpgradedConnection>
): THttpServerResponse;
begin
  if not IsHttpToken(Protocol) then
    raise EArgumentException.Create(
      'THttpServerResponse.Upgrade: `' + Protocol + '` is not a valid protocol name'
    );
  if not Assigned(Run) then
    raise EArgumentNilException.Create('THttpServerResponse.Upgrade: the procedure is nil');
  Result := THttpServerResponse.Create(200, TBodyKind.Upgrade, '');
  Result.FStatus := THttpStatus.SwitchingProtocols;
  Result.FProtocol := Protocol;
  Result.FRun := Run;
end;

class function THttpServerResponse.EventStream(
  const Write: TProc<TEventStreamWriter>;
  Status: Integer
): THttpServerResponse;
begin
  if not Assigned(Write) then
    raise EArgumentNilException.Create('THttpServerResponse.EventStream: the procedure is nil');
  Result := THttpServerResponse.Create(Status, TBodyKind.EventStream, 'text/event-stream');
  Result.FHeaders.SetValue('Cache-Control', 'no-cache');
  Result.FEvents := Write;
end;

function THttpServerResponse.WithHeader(const Name, Value: string): THttpServerResponse;
begin
  FHeaders.SetValue(Name, Value);
  Result := Self;
end;

{ THttpUpgradedConnection }

constructor THttpUpgradedConnection.Create(
  const Request: THttpServerRequest;
  const Stream: TStream
);
begin
  inherited Create;
  FRequest := Request;
  FStream := Stream;
end;

// The server asked to shut down before the procedure was set: it is called at once, in the
// connection's own task.
procedure THttpUpgradedConnection.SetOnShutdown(const Value: TProc);
begin
  FOnShutdown := Value;
  var Call := TakeShutdown;
  if Assigned(Call) then
    Call();
end;

// The procedure to call for a shutdown now, or nil: none is set, the server has not asked, or it
// was called.
function THttpUpgradedConnection.TakeShutdown: TProc;
begin
  Result := nil;
  if FShutdownRequested and not FShutdownCalled and Assigned(FOnShutdown) then
  begin
    FShutdownCalled := True;
    Result := FOnShutdown;
  end;
end;
