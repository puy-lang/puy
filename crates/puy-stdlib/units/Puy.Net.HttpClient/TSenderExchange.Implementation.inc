{ Requests over the host's sender (docs/design/wasm.md 3.5, 4.6) }

// Where the host has a sender of requests (the browser's fetch), THTTPClient sends over it: the
// host carries the request, follows the redirects and keeps the cookies, and the client keeps
// its own rules for the headers, the settings, the timeouts and the size of the body.
// docs/spec/stdlib/Puy.Net.HttpClient/Browser.md has the differences from the other targets.

type
  // The body of a response of the sender, read a piece at a time as it arrives: each read within
  // ResponseTimeout, the whole within Limits.MaxBodySize. Read-only, without seeking, like the
  // body of OpenStream on the other targets.
  TSenderBody = class(TStream)
  private
    FResponse: TSenderResponse;
    FTimeout: Integer;
    FMaxBodySize: Int64;
    FCount: Int64;
    FFinished: Boolean;
    FClosed: Boolean;
    function ReadPiece(Count: Integer): TBytes;
    procedure Finish;
    procedure Fail;
  protected
    function GetCanSeek: Boolean; override;
  public
    constructor Create(const Response: TSenderResponse; Timeout: Integer; MaxBodySize: Int64);
    destructor Destroy; override;
    function Read(var Buffer: TBytes; Offset, Count: Integer): Integer; overload; override;
    function Write(const Buffer: TBytes; Offset, Count: Integer): Integer; overload; override;
    function Seek(const Offset: Int64; Origin: TSeekOrigin): Int64; override;
    procedure Close; override;
  end;

constructor TSenderBody.Create(
  const Response: TSenderResponse;
  Timeout: Integer;
  MaxBodySize: Int64
);
begin
  inherited Create;
  FResponse := Response;
  FTimeout := Timeout;
  FMaxBodySize := MaxBodySize;
end;

destructor TSenderBody.Destroy;
begin
  Finish;
  inherited Destroy;
end;

// Stops the rest of the body (the sender cancels it) after a failure: later reads raise, so that
// a body cut short does not look whole.
procedure TSenderBody.Fail;
begin
  FClosed := True;
  FResponse.Close;
end;

// Stops the rest of the body (the sender cancels it).
procedure TSenderBody.Finish;
begin
  FFinished := True;
  FResponse.Close;
end;

function TSenderBody.GetCanSeek: Boolean;
begin
  Result := False;
end;

function TSenderBody.ReadPiece(Count: Integer): TBytes;
begin
  if FTimeout = -1 then
    Exit(FResponse.Read(Count));
  var Response := FResponse;
  Result := TTask.WithTimeout<TBytes>(
    Cardinal(FTimeout),
    function: TBytes
    begin
      Result := Response.Read(Count);
    end
  );
end;

function TSenderBody.Read(var Buffer: TBytes; Offset, Count: Integer): Integer;
begin
  if FClosed then
    raise EStreamError.Create('the stream is closed');
  if FFinished or (Count <= 0) then
    Exit(0);
  var Piece: TBytes;
  try
    Piece := ReadPiece(Count);
  except
    on E: EHttpSenderError do
    begin
      Fail;
      raise ENetHTTPClientException.Create('cannot read the body of the response: ' + E.Message);
    end;
    on Exception do
    begin
      Fail;
      raise;
    end;
  end;
  Result := Length(Piece);
  if Result = 0 then
  begin
    FFinished := True;
    Exit;
  end;
  FCount := FCount + Result;
  if (FMaxBodySize >= 0) and (FCount > FMaxBodySize) then
  begin
    Fail;
    raise ENetHTTPClientException.Create(
      'the HTTP message body is larger than ' + IntToStr(FMaxBodySize) + ' bytes'
    );
  end;
  BytesCopy(Buffer, Offset, Piece, 0, Result);
end;

function TSenderBody.Write(const Buffer: TBytes; Offset, Count: Integer): Integer;
begin
  raise EStreamError.Create('the HTTP body is read-only');
end;

function TSenderBody.Seek(const Offset: Int64; Origin: TSeekOrigin): Int64;
begin
  raise EStreamError.Create('the stream cannot seek');
end;

procedure TSenderBody.Close;
begin
  if FClosed then
    Exit;
  FClosed := True;
  Finish;
end;

procedure SenderNotSupported(const What: string; const Why: string = '');
begin
  var Msg := What + ' is not available in the browser';
  if Why <> '' then
    Msg := Msg + ': ' + Why;
  raise ENotSupportedException.Create(Msg);
end;

// The settings and requests the sender cannot honour: refused rather than ignored, when a
// request would use them (Browser.md 2).
procedure CheckSenderRequest(
  const Client: THTTPClient;
  const Method: string;
  const URI: TURI;
  const Source: TStream
);
begin
  var Upper := UpperCase(Method);
  if (Upper = 'CONNECT') or (Upper = 'TRACE') or (Upper = 'TRACK') then
    SenderNotSupported('the method `' + Method + '`');
  if (Source <> nil) and ((Upper = 'GET') or (Upper = 'HEAD')) then
    SenderNotSupported('a body in a `' + Method + '` request');
  if Client.FDialer <> nil then
    SenderNotSupported('THTTPClient.Dialer');
  if ProxyForURI(Client.FProxySettings, URI) <> '' then
    SenderNotSupported('THTTPClient.ProxySettings', 'the browser chooses the proxy');
  var Tls := Client.FTlsOptions;
  if (Tls.ServerName <> '') or (Tls.Trust <> nil) or (Tls.ClientCertificatePem <> '') or
      (Tls.ClientPrivateKeyPem <> '') or (Length(Tls.Alpn) > 0) or
      (Tls.MinVersion <> Default(TTlsVersion)) or Tls.DangerousAcceptAnyCertificate then
    SenderNotSupported('THTTPClient.TlsOptions', 'the browser makes the TLS connections');
  // The sender follows redirects its own way: any value but that of a new client is a setting it
  // cannot honour
  if Client.FMaxRedirects <> DefaultMaxRedirects then
    SenderNotSupported('THTTPClient.MaxRedirects', 'the browser follows the redirects');
  if Client.FAllowInsecureRedirects then
    SenderNotSupported('THTTPClient.AllowInsecureRedirects', 'the browser follows the redirects');
  if Client.FAllowCookies and (Client.FCookieManager.HeaderFor(URI) <> '') then
    SenderNotSupported(
      'sending the cookies of THTTPClient.CookieManager',
      'the browser sends those of its own store'
    );
end;

// The URL the sender gets: without the user name and password (they go in Authorization) and
// without the fragment.
function SenderURL(const URI: TURI): string;
begin
  Result := URI.Scheme + '://' + HostHeader(URI) + OriginTarget(URI);
end;

// The headers of the request, built like those of the other targets (spec 3), without Host and
// User-Agent (the browser's own) and the cookies of the manager (refused above).
function SenderHeaders(
  const Client: THTTPClient;
  const URI: TURI;
  const Source: TStream;
  const Given: THttpHeaders
): THttpHeaders;
begin
  var UserHeaders := THttpHeaders.Create;
  MergeHeaders(UserHeaders, Client.FCustomHeaders);
  MergeHeaders(UserHeaders, Given);
  Result := THttpHeaders.Create;
  AddRequestHeaders(Result, Client, Source <> nil, UserHeaders);
  AddCredentials(Result, URI);
end;

// Sends the request and waits for the head of the response within ConnectionTimeout.
function SenderRoundTrip(const Client: THTTPClient; const Request: TSenderRequest): TSenderResponse;
begin
  var Timeout := Client.FConnectionTimeout;
  try
    if Timeout = -1 then
      Result := SendRequest(Request)
    else
      Result := TTask.WithTimeout<TSenderResponse>(
        Cardinal(Timeout),
        function: TSenderResponse
        begin
          Result := SendRequest(Request);
        end
      );
  except
    on E: EHttpSenderError do
      raise ENetHTTPClientException.Create(
        'the request to `' + Request.Url + '` failed: ' + E.Message
      );
  end;
end;

function SendOverSender(
  const Client: THTTPClient;
  const Method, URL: string;
  const Source, ResponseContent: TStream;
  const Headers: THttpHeaders;
  Streaming: Boolean
): IHTTPResponse;
begin
  var URI := ParseTarget(URL);
  CheckSenderRequest(Client, Method, URI, Source);
  var Built := SenderHeaders(Client, URI, Source, Headers);
  // The writer checks the method as on the other targets (THttpHeaders checked the headers);
  // the head written to memory is dropped.
  var Check := THttpRequestHead.Create;
  Check.Method := Method;
  Check.Target := '/';
  THttpWriter.Create(TBytesStream.Create).WriteRequestHead(Check, 0);
  var Request := Default(TSenderRequest);
  Request.Method := Method;
  Request.Url := SenderURL(URI);
  for var Header in Built do
  begin
    Request.HeaderNames := Request.HeaderNames + [Header.Name];
    Request.HeaderValues := Request.HeaderValues + [Header.Value];
  end;
  Request.HasBody := Source <> nil;
  if Source <> nil then
    Request.Body := ReadToEnd(Source);
  Request.FollowRedirects := Client.FHandleRedirects;
  Request.WithCookies := Client.FAllowCookies;
  var Sent := SenderRoundTrip(Client, Request);
  var Body := TSenderBody.Create(Sent, Client.FResponseTimeout, Client.FLimits.MaxBodySize);
  var Status := Sent.Status;
  // Only a redirect the sender does not show (the browser's opaque one, status 0) cannot be
  // returned; a 3xx it shows (one without Location) is returned as on the other targets
  if Status = 0 then
  begin
    Body.Close;
    raise ENetHTTPClientException.Create(
      'the server answered with a redirect, which the browser does not show; ' +
          'set HandleRedirects to True to follow it'
    );
  end;
  var Head := THttpResponseHead.Create;
  Head.Version := THttpVersion.Http11;
  Head.StatusCode := Status;
  Head.ReasonPhrase := Sent.StatusText;
  var Names := Sent.HeaderNames;
  var Values := Sent.HeaderValues;
  for var I := 0 to High(Names) do
    Head.Headers.Add(Names[I], Values[I]);
  var Response := THTTPResponse.Create(Head);
  // A Content-Length over the limit fails before the body is read (spec 4); a response without
  // a body (HEAD, 1xx, 204, 304) keeps its Content-Length unchecked, as on the other targets.
  if not ResponseHasNoBody(Method, Status) and (Client.FLimits.MaxBodySize >= 0) then
  begin
    var Length := Response.ContentLength;
    if Length > Client.FLimits.MaxBodySize then
    begin
      Body.Close;
      raise ENetHTTPClientException.Create(
        'the HTTP message body is larger than ' + IntToStr(Client.FLimits.MaxBodySize) + ' bytes'
      );
    end;
  end;
  if Streaming then
  begin
    Response.FPlace := TBodyPlace.Connection;
    Response.FStream := Body;
  end
  else if ResponseContent <> nil then
  begin
    CopyStream(Body, ResponseContent);
    Response.FPlace := TBodyPlace.Given;
    Response.FStream := ResponseContent;
  end
  else
  begin
    Response.FContent := ReadToEnd(Body);
    Response.FHasContent := True;
    Response.FPlace := TBodyPlace.Memory;
    Response.FStream := TBytesStream.Create(Response.FContent);
  end;
  Result := Response;
end;
