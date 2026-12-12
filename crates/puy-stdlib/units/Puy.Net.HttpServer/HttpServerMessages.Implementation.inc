procedure CheckResponseStatus(Status: Integer);
begin
  if (Status < 200) or (Status > 599) then
    raise EArgumentOutOfRangeException.Create(
      'the HTTP status code ' + IntToStr(Status) +
          ' is not in 200..599'
    );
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

// The first pair named Name in the query (application/x-www-form-urlencoded); a pair whose
// name or value has a malformed percent-encoding is skipped.
function THttpServerRequest.QueryParam(const Name: string): string;
begin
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
      Exit(Value);
  end;
  Result := '';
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

function THttpServerResponse.WithHeader(const Name, Value: string): THttpServerResponse;
begin
  FHeaders.SetValue(Name, Value);
  Result := Self;
end;
