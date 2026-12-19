const
  ClientBufferSize = 16384;
  // The idle connections kept for one scheme, host and port, and how long one may rest.
  MaxIdlePerHost = 4;
  MaxIdleMilliseconds = 90000;
  // The 1xx responses read before the final one; a server sending more never gets to it.
  MaxInformationalResponses = 5;
  // The answer of a proxy that wants a user name and password (THttpStatus has no constant).
  ProxyAuthenticationRequired = 407;
  // MaxRedirects of a new client.
  DefaultMaxRedirects = 10;

type
  // One connection to a server or a proxy, with the reader and writer that keep its buffered
  // bytes.
  TClientConnection = class(TRefObject)
  public
    Key: string;
    Client: TIOStream;
    Reader: THttpReader;
    Writer: THttpWriter;
    IdleSince: Int64;
    Reused: Boolean;
    // THTTPClient.FConnectionVersion when the connection was made: the limits and TLS options
    // it was made with.
    Version: Integer;
    constructor Create(const Key: string; const Client: TIOStream; const Limits: THttpLimits);
    procedure Close;
  end;

  // The idle connections of one THTTPClient. A connection that rested longer than
  // MaxIdleMilliseconds is closed when the next request looks into the pool, and every idle
  // connection is closed when the client goes away.
  TClientPool = class(TRefObject)
  private
    FIdle: TList<TClientConnection>;
    FClock: TStopwatch;
    FHasClock: Boolean;
    FClosed: Boolean;
    function Now: Int64;
    procedure CloseExpired;
  public
    constructor Create;
    destructor Destroy; override;
    function Take(const Key: string): TClientConnection;
    procedure Put(const Connection: TClientConnection);
    procedure CloseAll;
  end;

  // The body of a response read from its connection: gives the connection back to the pool
  // once the body is read to the end, and closes it when the body is left behind or fails.
  TClientBody = class(TStream)
  private
    FInner: TStream;
    FConnection: TClientConnection;
    FPool: TClientPool;
    FReusable: Boolean;
    FFinished: Boolean;
    FReleased: Boolean;
    FClosed: Boolean;
    procedure Release(Reuse: Boolean);
  protected
    function GetCanSeek: Boolean; override;
  public
    constructor Create(
      const Inner: TStream;
      const Connection: TClientConnection;
      const Pool: TClientPool;
      Reusable: Boolean
    );
    destructor Destroy; override;
    function Read(var Buffer: TBytes; Offset, Count: Integer): Integer; overload; override;
    function Write(const Buffer: TBytes; Offset, Count: Integer): Integer; overload; override;
    function Seek(const Offset: Int64; Origin: TSeekOrigin): Int64; override;
    procedure Close; override;
    procedure Discard;
  end;

  TBodyPlace = (Memory, Given, Connection);

  THTTPResponse = class(TRefObject, IHTTPResponse)
  private
    FHead: THttpResponseHead;
    FPlace: TBodyPlace;
    FStream: TStream;
    FContent: TBytes;
    FHasContent: Boolean;
  public
    constructor Create(const Head: THttpResponseHead);
    function StatusCode: Integer;
    function StatusText: string;
    function Version: THttpVersion;
    function Headers: THttpHeaders;
    function HeaderValue(const Name: string): string;
    function ContentStream: TStream;
    function ContentAsString(const Encoding: TEncoding = nil): string;
    function ContentAsBytes: TBytes;
    function ContentLength: Int64;
    function MimeType: string;
    function ContentCharSet: string;
  end;

// A failure of the reader that is a decision of the client (http.md 3.4: a body over
// MaxBodySize is ENetHTTPClientException); other exceptions go on unchanged.
procedure RaiseBodyFailure(const E: Exception);
begin
  if (E is EHttpProtocolError) and
      (EHttpProtocolError(E).StatusCode = THttpStatus.ContentTooLarge) then
    raise ENetHTTPClientException.Create(E.Message);
end;

function ReadToEnd(const Stream: TStream): TBytes;
begin
  Result := nil;
  var Count := 0;
  var Chunk: TBytes;
  SetLength(Chunk, ClientBufferSize);
  var N := Stream.Read(Chunk, 0, Length(Chunk));
  while N > 0 do
  begin
    if Count + N > Length(Result) then
      SetLength(Result, Max(Count + N, 2 * Length(Result)));
    BytesCopy(Result, Count, Chunk, 0, N);
    Count := Count + N;
    N := Stream.Read(Chunk, 0, Length(Chunk));
  end;
  SetLength(Result, Count);
end;

procedure CopyStream(const Source, Target: TStream);
begin
  var Chunk: TBytes;
  SetLength(Chunk, ClientBufferSize);
  var N := Source.Read(Chunk, 0, Length(Chunk));
  while N > 0 do
  begin
    Target.Write(Chunk, 0, N);
    N := Source.Read(Chunk, 0, Length(Chunk));
  end;
end;

{ TClientConnection }

constructor TClientConnection.Create(
  const Key: string;
  const Client: TIOStream;
  const Limits: THttpLimits
);
begin
  inherited Create;
  Self.Key := Key;
  Self.Client := Client;
  Reader := THttpReader.Create(Client, Limits);
  Writer := THttpWriter.Create(Client);
end;

procedure TClientConnection.Close;
begin
  Client.Close;
end;

{ TClientPool }

constructor TClientPool.Create;
begin
  inherited Create;
  FIdle := TList<TClientConnection>.Create;
  // Without a clock no connection rests too long: they are closed with the client.
  try
    FClock := TStopwatch.StartNew;
    FHasClock := True;
  except
    on ENotSupportedException do
      FHasClock := False;
  end;
end;

function TClientPool.Now: Int64;
begin
  if FHasClock then
    Result := FClock.ElapsedMilliseconds
  else
    Result := 0;
end;

destructor TClientPool.Destroy;
begin
  CloseAll;
  FIdle.Free;
  inherited Destroy;
end;

procedure TClientPool.CloseExpired;
begin
  var Current := Now;
  var I := 0;
  while I < FIdle.Count do
  begin
    if Current - FIdle[I].IdleSince > MaxIdleMilliseconds then
    begin
      var Expired := FIdle[I];
      FIdle.Delete(I);
      Expired.Close;
    end
    else
      Inc(I);
  end;
end;

// The connection to Key that rested last, or nil.
function TClientPool.Take(const Key: string): TClientConnection;
begin
  CloseExpired;
  if FClosed then
    Exit(nil);
  for var I := FIdle.Count - 1 downto 0 do
    if FIdle[I].Key = Key then
    begin
      Result := FIdle[I];
      FIdle.Delete(I);
      Result.Reused := True;
      Exit;
    end;
  Result := nil;
end;

procedure TClientPool.Put(const Connection: TClientConnection);
begin
  CloseExpired;
  if FClosed then
  begin
    Connection.Close;
    Exit;
  end;
  var Count := 0;
  for var Idle in FIdle do
    if Idle.Key = Connection.Key then
      Inc(Count);
  if Count >= MaxIdlePerHost then
  begin
    Connection.Close;
    Exit;
  end;
  Connection.IdleSince := Now;
  FIdle.Add(Connection);
end;

procedure TClientPool.CloseAll;
begin
  FClosed := True;
  var Connections := FIdle.ToArray;
  FIdle.Clear;
  for var Idle in Connections do
    Idle.Close;
end;

{ TClientBody }

constructor TClientBody.Create(
  const Inner: TStream;
  const Connection: TClientConnection;
  const Pool: TClientPool;
  Reusable: Boolean
);
begin
  inherited Create;
  FInner := Inner;
  FConnection := Connection;
  FPool := Pool;
  FReusable := Reusable;
end;

destructor TClientBody.Destroy;
begin
  Release(False);
  inherited Destroy;
end;

procedure TClientBody.Release(Reuse: Boolean);
begin
  if FReleased then
    Exit;
  FReleased := True;
  if Reuse then
    FPool.Put(FConnection)
  else
    FConnection.Close;
  FConnection := nil;
end;

function TClientBody.GetCanSeek: Boolean;
begin
  Result := False;
end;

function TClientBody.Read(var Buffer: TBytes; Offset, Count: Integer): Integer;
begin
  if FClosed then
    raise EStreamError.Create('the stream is closed');
  if FFinished then
    Exit(0);
  try
    Result := FInner.Read(Buffer, Offset, Count);
  except
    on E: Exception do
    begin
      Release(False);
      RaiseBodyFailure(E);
      raise;
    end;
  end;
  if (Result = 0) and (Count > 0) then
  begin
    FFinished := True;
    Release(FReusable);
  end;
end;

function TClientBody.Write(const Buffer: TBytes; Offset, Count: Integer): Integer;
begin
  raise EStreamError.Create('the HTTP body is read-only');
end;

function TClientBody.Seek(const Offset: Int64; Origin: TSeekOrigin): Int64;
begin
  raise EStreamError.Create('the stream cannot seek');
end;

procedure TClientBody.Close;
begin
  if FClosed then
    Exit;
  FClosed := True;
  Release(False);
end;

// Reads and drops the rest of the body of a response the client does not return (a redirect),
// keeping the connection when the rest is short.
procedure TClientBody.Discard;
begin
  if FReleased then
    Exit;
  var Reuse := False;
  if FReusable then
    try
      Reuse := FConnection.Reader.DiscardBody(FInner);
    except
      on Exception do
        Reuse := False;
    end;
  FFinished := True;
  Release(Reuse);
end;

{ THTTPResponse }

constructor THTTPResponse.Create(const Head: THttpResponseHead);
begin
  inherited Create;
  FHead := Head;
end;

function THTTPResponse.StatusCode: Integer;
begin
  Result := FHead.StatusCode;
end;

function THTTPResponse.StatusText: string;
begin
  Result := FHead.ReasonPhrase;
end;

function THTTPResponse.Version: THttpVersion;
begin
  Result := FHead.Version;
end;

function THTTPResponse.Headers: THttpHeaders;
begin
  Result := FHead.Headers;
end;

function THTTPResponse.HeaderValue(const Name: string): string;
begin
  Result := FHead.Headers.Value(Name);
end;

function THTTPResponse.ContentStream: TStream;
begin
  Result := FStream;
end;

function THTTPResponse.ContentAsBytes: TBytes;
begin
  if FPlace = TBodyPlace.Given then
    raise EInvalidOperation.Create(
      'the response body was written to the stream given to the request; read that stream'
    );
  if not FHasContent then
  begin
    FContent := ReadToEnd(FStream);
    FHasContent := True;
  end;
  Result := FContent;
end;

function THTTPResponse.ContentAsString(const Encoding: TEncoding): string;
begin
  var Chosen := Encoding;
  if Chosen = nil then
  begin
    var CharSet := LowerCase(ContentCharSet);
    if (CharSet = '') or (CharSet = 'utf-8') or (CharSet = 'utf8') then
      Chosen := TEncoding.UTF8
    else if (CharSet = 'us-ascii') or (CharSet = 'ascii') then
      Chosen := TEncoding.ASCII
    else if CharSet = 'utf-16le' then
      Chosen := TEncoding.Unicode
    else if CharSet = 'utf-16be' then
      Chosen := TEncoding.BigEndianUnicode
    else
      raise ENetHTTPClientException.Create(
        'the charset `' + ContentCharSet +
            '` is not supported; read the body with ContentAsBytes'
      );
  end;
  Result := Chosen.GetString(ContentAsBytes);
end;

function THTTPResponse.ContentLength: Int64;
begin
  var Text := FHead.Headers.Value('Content-Length');
  if Text = '' then
    Exit(-1);
  Result := StrToInt64(Text);
end;

function THTTPResponse.MimeType: string;
begin
  var Text := FHead.Headers.Value('Content-Type');
  var Semicolon := Pos(';', Text);
  if Semicolon > 0 then
    Text := Copy(Text, 1, Semicolon - 1);
  Result := LowerCase(Trim(Text));
end;

// The value of the charset parameter of Content-Type, without quotes, or ''.
function THTTPResponse.ContentCharSet: string;
begin
  var Parameters := FHead.Headers.Value('Content-Type');
  var Semicolon := Pos(';', Parameters);
  while Semicolon > 0 do
  begin
    Parameters := Copy(Parameters, Semicolon + 1, Length(Parameters));
    Semicolon := Pos(';', Parameters);
    var Parameter := Parameters;
    if Semicolon > 0 then
      Parameter := Copy(Parameters, 1, Semicolon - 1);
    var Equals := Pos('=', Parameter);
    if (Equals > 0) and SameText(Trim(Copy(Parameter, 1, Equals - 1)), 'charset') then
    begin
      Result := Trim(Copy(Parameter, Equals + 1, Length(Parameter)));
      if (Length(Result) >= 2) and (Result[1] = '"') and (Result[Length(Result)] = '"') then
        Result := Copy(Result, 2, Length(Result) - 2);
      Exit;
    end;
  end;
  Result := '';
end;

{ THTTPClient }

procedure CheckClientTimeout(const Name: string; Value: Integer);
begin
  if Value < -1 then
    raise EArgumentOutOfRangeException.Create('THTTPClient.' + Name + ' must be -1 or more');
end;

function IsRedirect(Status: Integer): Boolean;
begin
  Result := (Status = THttpStatus.MovedPermanently) or (Status = THttpStatus.Found) or
      (Status = THttpStatus.SeeOther) or (Status = THttpStatus.TemporaryRedirect) or
      (Status = THttpStatus.PermanentRedirect);
end;

// The methods a request may be sent again for on a new connection (http.md 4.4).
function IsIdempotent(const Method: string): Boolean;
begin
  Result := (Method = 'GET') or (Method = 'HEAD') or (Method = 'OPTIONS') or (Method = 'PUT') or
      (Method = 'DELETE');
end;

function ParseTarget(const URL: string): TURI;
begin
  Result := TURI.Create(URL);
  if (Result.Scheme <> 'http') and (Result.Scheme <> 'https') then
    raise ENetHTTPClientException.Create('the URL scheme `' + Result.Scheme + '` is not supported');
  if Result.Host = '' then
    raise ENetHTTPClientException.Create('the URL `' + URL + '` has no host');
end;

function OriginOf(const URI: TURI): string;
begin
  Result := URI.Scheme + '://' + URI.Host + ':' + IntToStr(URI.Port);
end;

function DefaultPort(const Scheme: string): Integer;
begin
  if Scheme = 'https' then
    Result := 443
  else
    Result := 80;
end;

// host:port, the target of CONNECT and the name of a proxy in messages.
function Authority(const URI: TURI): string;
begin
  Result := HttpHostText(URI.Host) + ':' + IntToStr(URI.Port);
end;

function HostHeader(const URI: TURI): string;
begin
  Result := HttpHostText(URI.Host);
  if URI.Port <> DefaultPort(URI.Scheme) then
    Result := Result + ':' + IntToStr(URI.Port);
end;

function HasCredentials(const URI: TURI): Boolean;
begin
  Result := (URI.UserName <> '') or (URI.Password <> '');
end;

// The target of a request in origin form: the path ('/' when empty) and the query.
function OriginTarget(const URI: TURI): string;
begin
  Result := URI.Path;
  if Result = '' then
    Result := '/';
  if URI.Query <> '' then
    Result := Result + '?' + URI.Query;
end;

// Whether the response to Method with Status has no body (HEAD, 1xx, 204, 304).
function ResponseHasNoBody(const Method: string; Status: Integer): Boolean;
begin
  Result := (Method = 'HEAD') or (Status < 200) or (Status = THttpStatus.NoContent) or
      (Status = THttpStatus.NotModified);
end;

{ TProxySettings }

constructor TProxySettings.Create(const URL: string);
begin
  HttpProxy := URL;
  HttpsProxy := URL;
  NoProxy := '';
  BypassLoopback := False;
end;

constructor TProxySettings.Create(
  const Host: string;
  Port: Integer;
  const UserName, Password: string
);
begin
  var UserInfo := '';
  if (UserName <> '') or (Password <> '') then
  begin
    UserInfo := TURI.URLEncode(UserName);
    if Password <> '' then
      UserInfo := UserInfo + ':' + TURI.URLEncode(Password);
    UserInfo := UserInfo + '@';
  end;
  HttpProxy := 'http://' + UserInfo + HttpHostText(Host) + ':' + IntToStr(Port);
  HttpsProxy := HttpProxy;
  NoProxy := '';
  BypassLoopback := False;
end;

class function TProxySettings.None: TProxySettings;
begin
  Result := Default(TProxySettings);
end;

// Name in lower case, or else in upper case when Upper is allowed ('' counts as not set).
function ProxyVariable(const Name: string; Upper: Boolean): string;
begin
  Result := GetEnvironmentVariable(Name);
  if (Result = '') and Upper then
    Result := GetEnvironmentVariable(UpperCase(Name));
end;

class function TProxySettings.FromEnvironment: TProxySettings;
begin
  // Under CGI, HTTP_PROXY may be the Proxy header of the request (httpoxy).
  var Cgi := GetEnvironmentVariable('REQUEST_METHOD') <> '';
  Result := Default(TProxySettings);
  Result.HttpProxy := ProxyVariable('http_proxy', not Cgi);
  Result.HttpsProxy := ProxyVariable('https_proxy', True);
  Result.NoProxy := ProxyVariable('no_proxy', True);
  Result.BypassLoopback := True;
end;

// The proxy URL Text as a request uses it: http:// when it names no scheme.
function ParseProxy(const Text: string): TURI;
begin
  var URL := Trim(Text);
  if Pos('://', URL) = 0 then
    URL := 'http://' + URL;
  try
    Result := TURI.Create(URL);
  except
    on E: EArgumentException do
      raise ENetHTTPClientException.Create(
        'the proxy URL `' + Text + '` is not valid: ' + E.Message
      );
  end;
  if Result.Scheme <> 'http' then
    raise ENetHTTPClientException.Create(
      'the proxy scheme `' + Result.Scheme +
          '` is not supported; the proxy must be an http:// URL'
    );
  if Result.Host = '' then
    raise ENetHTTPClientException.Create('the proxy URL `' + Text + '` has no host');
end;

function IsLoopbackHost(const Host: string): Boolean;
begin
  if (Host = 'localhost') or
      ((Length(Host) > 10) and (Copy(Host, Length(Host) - 9, 10) = '.localhost')) then
    Exit(True);
  var Address: TIPAddress;
  Result := TIPAddress.TryParse(Host, Address) and Address.IsLoopback;
end;

// Whether Address is in the block Prefix/Bits of the same family.
function InBlock(const Address, Prefix: TIPAddress; Bits: Integer): Boolean;
begin
  if Address.Family <> Prefix.Family then
    Exit(False);
  var A := Address.GetBytes;
  var P := Prefix.GetBytes;
  if (Bits < 0) or (Bits > 8 * Length(A)) then
    Exit(False);
  for var I := 0 to Length(A) - 1 do
  begin
    var Take := Min(8, Max(0, Bits - 8 * I));
    if Take = 0 then
      Exit(True);
    var Mask := ($FF shl (8 - Take)) and $FF;
    if (A[I] and Mask) <> (P[I] and Mask) then
      Exit(False);
  end;
  Result := True;
end;

// Whether one entry of NoProxy names the host and port of URI: `*`; an IP address or a CIDR
// block the host is in; a host name that matches the host or a domain above it (a leading `.`
// or `*.` is the same); each but `*` and a block with an optional :port.
function NoProxyEntryMatches(const Text: string; const URI: TURI): Boolean;
begin
  var Entry := LowerCase(Trim(Text));
  if Entry = '*' then
    Exit(True);
  var Host := URI.Host;
  var Address: TIPAddress;
  var IsAddress := TIPAddress.TryParse(Host, Address);
  var EntryAddress: TIPAddress;
  var Slash := Pos('/', Entry);
  if Slash > 0 then
  begin
    var Bits := 0;
    Result := IsAddress and TIPAddress.TryParse(Copy(Entry, 1, Slash - 1), EntryAddress) and
        TryStrToInt(Copy(Entry, Slash + 1, Length(Entry)), Bits) and
        InBlock(Address, EntryAddress, Bits);
    Exit;
  end;
  var Port := -1;
  if (Entry <> '') and (Entry[1] = '[') then
  begin
    var Close := Pos(']', Entry);
    if Close = 0 then
      Exit(False);
    var Rest := Copy(Entry, Close + 1, Length(Entry));
    Entry := Copy(Entry, 2, Close - 2);
    if Rest <> '' then
      if (Rest[1] <> ':') or not TryStrToInt(Copy(Rest, 2, Length(Rest)), Port) then
        Exit(False);
  end
  else
  begin
    var Colon := Pos(':', Entry);
    // One colon is host:port; more is a bare IPv6 address.
    if (Colon > 0) and (Pos(':', Copy(Entry, Colon + 1, Length(Entry))) = 0) then
    begin
      if not TryStrToInt(Copy(Entry, Colon + 1, Length(Entry)), Port) then
        Exit(False);
      Entry := Copy(Entry, 1, Colon - 1);
    end;
  end;
  if (Port <> -1) and (Port <> URI.Port) then
    Exit(False);
  if IsAddress then
    Exit(TIPAddress.TryParse(Entry, EntryAddress) and (Address = EntryAddress));
  if (Length(Entry) >= 2) and (Entry[1] = '*') and (Entry[2] = '.') then
    Entry := Copy(Entry, 2, Length(Entry));
  if (Entry <> '') and (Entry[1] = '.') then
    Entry := Copy(Entry, 2, Length(Entry));
  if Entry = '' then
    Exit(False);
  Result := (Host = Entry) or
      ((Length(Host) > Length(Entry)) and
      (Copy(Host, Length(Host) - Length(Entry), Length(Entry) + 1) = '.' + Entry));
end;

// Whether a request to URI goes without a proxy.
function BypassesProxy(const Settings: TProxySettings; const URI: TURI): Boolean;
begin
  if Settings.BypassLoopback and IsLoopbackHost(URI.Host) then
    Exit(True);
  for var Entry in Settings.NoProxy.Split([',']) do
    if NoProxyEntryMatches(Entry, URI) then
      Exit(True);
  Result := False;
end;

// The proxy URL for a connection to URI, or '' (TProxySettings.ProxyFor).
function ProxyForURI(const Settings: TProxySettings; URI: TURI): string;
begin
  if (URI.Scheme = 'http') or (URI.Scheme = 'ws') then
  begin
    Result := Settings.HttpProxy;
    if URI.Port = -1 then
      URI.Port := 80;
  end
  else if (URI.Scheme = 'https') or (URI.Scheme = 'wss') then
  begin
    Result := Settings.HttpsProxy;
    if URI.Port = -1 then
      URI.Port := 443;
  end
  else
    Exit('');
  if (Trim(Result) = '') or BypassesProxy(Settings, URI) then
    Result := '';
end;

function TProxySettings.ProxyFor(const URL: string): string;
begin
  Result := ProxyForURI(Self, TURI.Create(URL));
end;

// Raises for a proxy that refused Action (407 included); CredentialsSent tells whether a user
// name and password went with the request.
procedure RaiseProxyFailure(
  const Proxy: TURI;
  CredentialsSent: Boolean;
  const Head: THttpResponseHead;
  const Action: string
);
begin
  var Status := IntToStr(Head.StatusCode);
  if Head.ReasonPhrase <> '' then
    Status := Status + ' ' + Head.ReasonPhrase;
  var Name := 'the proxy `' + Authority(Proxy) + '`';
  if Head.StatusCode = ProxyAuthenticationRequired then
  begin
    if CredentialsSent then
      raise ENetHTTPClientException.Create(
        Name + ' did not accept the user name and password: ' + Status
      );
    raise ENetHTTPClientException.Create(Name + ' requires a user name and password: ' + Status);
  end;
  raise ENetHTTPClientException.Create(Name + ' refused ' + Action + ': ' + Status);
end;

// Puts the headers of From over Into: every name in From replaces the headers of that name.
// Host is the client's own.
procedure MergeHeaders(const Into, From: THttpHeaders);
begin
  if From = nil then
    Exit;
  for var Header in From do
    Into.Remove(Header.Name);
  for var Header in From do
    if not SameText(Header.Name, 'Host') then
      Into.Add(Header.Name, Header.Value);
end;

constructor THTTPClient.Create;
begin
  inherited Create;
  FPool := TClientPool.Create;
  FConnectionTimeout := 60000;
  FSendTimeout := 60000;
  FResponseTimeout := 60000;
  FHandleRedirects := True;
  FMaxRedirects := DefaultMaxRedirects;
  FCustomHeaders := THttpHeaders.Create;
  FUserAgent := 'Puy/' + TRuntime.Version;
  FLimits := THttpLimits.ClientDefault;
  FProxySettings := TProxySettings.FromEnvironment;
  FAllowCookies := True;
  FCookieManager := TCookieManager.Create;
end;

destructor THTTPClient.Destroy;
begin
  if FPool <> nil then
    TClientPool(FPool).CloseAll;
  inherited Destroy;
end;

procedure THTTPClient.SetConnectionTimeout(Value: Integer);
begin
  CheckClientTimeout('ConnectionTimeout', Value);
  FConnectionTimeout := Value;
end;

procedure THTTPClient.SetSendTimeout(Value: Integer);
begin
  CheckClientTimeout('SendTimeout', Value);
  FSendTimeout := Value;
end;

procedure THTTPClient.SetResponseTimeout(Value: Integer);
begin
  CheckClientTimeout('ResponseTimeout', Value);
  FResponseTimeout := Value;
end;

procedure THTTPClient.SetMaxRedirects(Value: Integer);
begin
  if Value < 0 then
    raise EArgumentOutOfRangeException.Create('THTTPClient.MaxRedirects must be 0 or more');
  FMaxRedirects := Value;
end;

procedure THTTPClient.SetLimits(const Value: THttpLimits);
begin
  // The reader checks the limits with the messages of THttpLimits.
  THttpReader.Create(nil, Value);
  FLimits := Value;
  Inc(FConnectionVersion);
end;

procedure THTTPClient.SetTlsOptions(const Value: TTlsClientOptions);
begin
  FTlsOptions := Value;
  Inc(FConnectionVersion);
end;

procedure THTTPClient.SetDialer(const Value: IStreamDialer);
begin
  var PreviousPool := TClientPool(FPool);
  FPool := TClientPool.Create;
  FDialer := Value;
  // Responses still being read return their connections to the closed pool.
  PreviousPool.CloseAll;
end;

procedure THTTPClient.SetCookieManager(const Value: TCookieManager);
begin
  if Value = nil then
    raise EArgumentNilException.Create(
      'THTTPClient.CookieManager must not be nil; set AllowCookies to False to use no cookies'
    );
  FCookieManager := Value;
end;

function THTTPClient.GetCustomHeader(const Name: string): string;
begin
  Result := FCustomHeaders.Value(Name);
end;

procedure THTTPClient.SetCustomHeader(const Name, Value: string);
begin
  if Value = '' then
    FCustomHeaders.Remove(Name)
  else
    FCustomHeaders.SetValue(Name, Value);
end;

// Adds the headers of the client and of the caller (spec 3, after Host and User-Agent): Accept,
// Content-Type for a request with a body, then UserHeaders (CustomHeaders with the caller's
// headers merged in).
procedure AddRequestHeaders(
  const Headers: THttpHeaders;
  const Client: THTTPClient;
  HasBody: Boolean;
  const UserHeaders: THttpHeaders
);
begin
  if Client.FAccept <> '' then
    Headers.Add('Accept', Client.FAccept);
  if HasBody and (Client.FContentType <> '') then
    Headers.Add('Content-Type', Client.FContentType);
  MergeHeaders(Headers, UserHeaders);
  if not HasBody then
    Headers.Remove('Content-Type');
end;

// The user name and password of URI as Authorization; a header of the caller wins over them.
procedure AddCredentials(const Headers: THttpHeaders; const URI: TURI);
begin
  if HasCredentials(URI) and not Headers.Contains('Authorization') then
    Headers.Add('Authorization', HttpBasicCredentials(URI));
end;

type
  // One request as the client sends it, followed through its redirects.
  TClientExchange = class(TRefObject)
  private
    FClient: THTTPClient;
    FPool: TClientPool;
    FDialer: IStreamDialer;
    FMethod: string;
    FURI: TURI;
    FOrigin: string;
    FSource: TStream;
    FSourceStart: Int64;
    FUserHeaders: THttpHeaders;
    FCrossOrigin: Boolean;
    // The proxy of the current target, when it has one (FProxied).
    FProxied: Boolean;
    FProxyText: string;
    FProxy: TURI;
    function RequestHead: THttpRequestHead;
    function BodyLength: Int64;
    function Rewind: Boolean;
    function ConnectionKey: string;
    procedure ChooseProxy;
    function CallerProxyCredentials: string;
    procedure ProxyFailure(const Head: THttpResponseHead; const Action: string);
    function Open(Timeout: Integer): TIOStream;
    function Connect: TClientConnection;
    function TrySend(const Connection: TClientConnection; out Head: THttpResponseHead): Boolean;
  public
    constructor Create(
      const Client: THTTPClient;
      const Method: string;
      const URI: TURI;
      const Source: TStream;
      const Headers: THttpHeaders
    );
    function RoundTrip(out Body: TClientBody): THttpResponseHead;
    function Follow(
      const Head: THttpResponseHead;
      const Body: TClientBody;
      var Redirects: Integer
    ): Boolean;
  end;

constructor TClientExchange.Create(
  const Client: THTTPClient;
  const Method: string;
  const URI: TURI;
  const Source: TStream;
  const Headers: THttpHeaders
);
begin
  inherited Create;
  FClient := Client;
  FMethod := Method;
  FURI := URI;
  FOrigin := OriginOf(URI);
  FSource := Source;
  if (Source <> nil) and Source.CanSeek then
    FSourceStart := Source.Position;
  FUserHeaders := THttpHeaders.Create;
  MergeHeaders(FUserHeaders, Client.FCustomHeaders);
  MergeHeaders(FUserHeaders, Headers);
  // The writer checks the method and the target before any connection is made; the head
  // written to memory is dropped.
  THttpWriter.Create(TBytesStream.Create).WriteRequestHead(RequestHead, 0);
end;

function TClientExchange.RequestHead: THttpRequestHead;
begin
  Result := THttpRequestHead.Create;
  Result.Method := FMethod;
  Result.Target := OriginTarget(FURI);
  // Through a proxy an http:// request names its whole URL (without the user name and password).
  var ToProxy := FProxied and (FURI.Scheme = 'http');
  if ToProxy then
    Result.Target := 'http://' + HostHeader(FURI) + Result.Target;
  var Headers := Result.Headers;
  Headers.Add('Host', HostHeader(FURI));
  if FClient.FUserAgent <> '' then
    Headers.Add('User-Agent', FClient.FUserAgent);
  AddRequestHeaders(Headers, FClient, FSource <> nil, FUserHeaders);
  if FCrossOrigin then
  begin
    Headers.Remove('Authorization');
    Headers.Remove('Cookie');
    Headers.Remove('Proxy-Authorization');
  end;
  // The cookies of the manager go after the caller's, in one Cookie header (http.md 4.7).
  if FClient.FAllowCookies then
  begin
    var Stored := FClient.FCookieManager.HeaderFor(FURI);
    if Stored <> '' then
    begin
      var Value := '';
      for var Given in Headers.Values('Cookie') do
        if Given <> '' then
          Value := Value + Given + '; ';
      Headers.SetValue('Cookie', Value + Stored);
    end;
  end;
  AddCredentials(Headers, FURI);
  // Proxy-Authorization is for a proxy only: a request that goes directly or through a tunnel
  // does not carry it to the server (a tunnel sends the caller's on CONNECT).
  if not ToProxy then
    Headers.Remove('Proxy-Authorization')
  else if HasCredentials(FProxy) and not Headers.Contains('Proxy-Authorization') then
    Headers.Add('Proxy-Authorization', HttpBasicCredentials(FProxy));
end;

function TClientExchange.BodyLength: Int64;
begin
  if FSource = nil then
    Result := 0
  else if FSource.CanSeek then
    Result := Max(FSource.Size - FSource.Position, Int64(0))
  else
    Result := -1;
end;

// Puts the body back at its start for sending it again; False when the body cannot seek.
function TClientExchange.Rewind: Boolean;
begin
  if FSource = nil then
    Exit(True);
  if not FSource.CanSeek then
    Exit(False);
  FSource.Position := FSourceStart;
  Result := True;
end;

// Decides the proxy of the current target (http.md 4.6).
procedure TClientExchange.ChooseProxy;
begin
  if FDialer <> nil then
  begin
    FProxied := False;
    Exit;
  end;
  FProxyText := ProxyForURI(FClient.FProxySettings, FURI);
  FProxied := FProxyText <> '';
  if FProxied then
    FProxy := ParseProxy(FProxyText);
end;

// The pool keeps connections apart by where they lead: an http:// proxy carries requests to any
// host, a tunnel through one leads to one server.
function TClientExchange.ConnectionKey: string;
begin
  if not FProxied then
    Result := OriginOf(FURI)
  else if FURI.Scheme = 'http' then
    Result := 'proxy ' + FProxy.ToString
  else
    Result := 'proxy ' + FProxy.ToString + ' ' + OriginOf(FURI);
end;

// The caller's Proxy-Authorization, or '' (dropped after a redirect to another origin).
function TClientExchange.CallerProxyCredentials: string;
begin
  Result := '';
  if not FCrossOrigin then
    Result := FUserHeaders.Value('Proxy-Authorization');
end;

// Raises for a proxy that refused Action (407 included).
procedure TClientExchange.ProxyFailure(const Head: THttpResponseHead; const Action: string);
begin
  RaiseProxyFailure(
    FProxy,
    HasCredentials(FProxy) or (CallerProxyCredentials <> ''),
    Head,
    Action
  );
end;

// Opens the transport and completes the TLS handshake for https://.
function TClientExchange.Open(Timeout: Integer): TIOStream;
begin
  var Client: TIOStream;
  if FDialer <> nil then
  begin
    Client := FDialer.Dial(Timeout);
    if Client = nil then
      raise EInvalidOperation.Create('THTTPClient.Dialer: Dial returned nil');
  end
  else if FProxied and (FURI.Scheme = 'https') then
  begin
    // The tunnel carries the client's User-Agent and the caller's Proxy-Authorization (which
    // wins over the proxy URL's user name and password, and like Authorization is not sent after
    // a redirect to another origin).
    var Headers := THttpHeaders.Create;
    if FClient.FUserAgent <> '' then
      Headers.Add('User-Agent', FClient.FUserAgent);
    var Given := CallerProxyCredentials;
    if Given <> '' then
      Headers.Add('Proxy-Authorization', Given);
    var Dialer := THttpProxyDialer.Create(FProxyText, FURI.Host, FURI.Port, Headers);
    Dialer.Limits := FClient.FLimits;
    Client := Dialer.Dial;
  end
  else if FProxied then
    Client := TTcpClient.Connect(FProxy.Host, FProxy.Port)
  else
    Client := TTcpClient.Connect(FURI.Host, FURI.Port);
  try
    if FURI.Scheme = 'http' then
      Exit(Client);
    var Options := FClient.FTlsOptions;
    if Options.ServerName = '' then
      Options.ServerName := FURI.Host;
    Options.Alpn := ['http/1.1'];
    var Tls := TTlsStream.Create(Client, Options);
    Tls.Handshake;
    Result := Tls;
  except
    Client.Close;
    raise;
  end;
end;

// ConnectionTimeout covers the whole of Open, including a custom Dial and the TLS handshake.
function TClientExchange.Connect: TClientConnection;
begin
  var Client: TIOStream;
  var Timeout := FClient.FConnectionTimeout;
  if Timeout = -1 then
    Client := Open(-1)
  else
  begin
    var Started: Int64 := 0;
    if FDialer <> nil then
      Started := FPool.Now;
    Client := TTask.WithTimeout<TIOStream>(
      Cardinal(Timeout),
      function: TIOStream
      begin
        var Remaining := Timeout;
        if FDialer <> nil then
          Remaining := Integer(Max(Int64(0), Timeout - (FPool.Now - Started)));
        Result := Open(Remaining);
      end
    );
  end;
  Result := TClientConnection.Create(ConnectionKey, Client, FClient.FLimits);
  Result.Version := FClient.FConnectionVersion;
end;

// Sends the request and reads the head of the final response (1xx other than 101 are skipped).
// False when a connection from the pool turned out to be closed before the head of the answer:
// an ESocketError of the connection while writing or reading, or its end before any byte. An
// exception of the caller's Source is not a closed connection and goes on unchanged.
function TClientExchange.TrySend(
  const Connection: TClientConnection;
  out Head: THttpResponseHead
): Boolean;
begin
  Head := nil;
  Connection.Client.WriteTimeout := FClient.FSendTimeout;
  Connection.Client.ReadTimeout := FClient.FResponseTimeout;
  var SourceFailed := False;
  try
    var Body := Connection.Writer.WriteRequestHead(RequestHead, BodyLength);
    if FSource <> nil then
    begin
      var Chunk: TBytes;
      SetLength(Chunk, ClientBufferSize);
      var N := 0;
      repeat
        try
          N := FSource.Read(Chunk, 0, Length(Chunk));
        except
          SourceFailed := True;
          raise;
        end;
        if N > 0 then
          Body.Write(Chunk, 0, N);
      until N = 0;
    end;
    Body.Close;
    Head := Connection.Reader.ReadResponseHead;
  except
    on E: ESocketError do
      if Connection.Reused and not SourceFailed then
        Exit(False)
      else
        raise;
  end;
  if Head = nil then
  begin
    if Connection.Reused then
      Exit(False);
    raise EHttpProtocolError.Create('the server closed the connection before sending a response');
  end;
  var Informational := 0;
  while (Head.StatusCode < 200) and (Head.StatusCode <> THttpStatus.SwitchingProtocols) do
  begin
    Inc(Informational);
    if Informational > MaxInformationalResponses then
      raise EHttpProtocolError.Create(
        'the server sent more than ' +
            IntToStr(MaxInformationalResponses) + ' informational (1xx) responses'
      );
    Head := Connection.Reader.ReadResponseHead;
    if Head = nil then
      raise EHttpProtocolError.Create('the server closed the connection before sending a response');
  end;
  Result := True;
end;

function TClientExchange.RoundTrip(out Body: TClientBody): THttpResponseHead;
begin
  // Use the dialer and its pool together, even if the client changes them while this request waits.
  FDialer := FClient.FDialer;
  FPool := TClientPool(FClient.FPool);
  ChooseProxy;
  var Connection := FPool.Take(ConnectionKey);
  // A connection kept from before the limits or the TLS options changed uses the old ones.
  if (Connection <> nil) and (Connection.Version <> FClient.FConnectionVersion) then
  begin
    Connection.Close;
    Connection := nil;
  end;
  if Connection = nil then
    Connection := Connect;
  try
    if not TrySend(Connection, Result) then
    begin
      // A pooled connection the server had closed: once more on a new one, when that is safe.
      Connection.Close;
      if not (IsIdempotent(FMethod) and Rewind) then
        raise EHttpProtocolError.Create(
          'the server closed the connection before sending a response'
        );
      Connection := Connect;
      TrySend(Connection, Result);
    end;
    if FProxied and (FURI.Scheme = 'http') and
        (Result.StatusCode = ProxyAuthenticationRequired) then
      ProxyFailure(Result, 'the request');
    if FClient.FAllowCookies then
      FClient.FCookieManager.StoreResponse(FURI, Result.Headers.Values('Set-Cookie'));
    var Inner: TStream;
    try
      Inner := Connection.Reader.OpenResponseBody(Result, FMethod);
    except
      on E: Exception do
      begin
        RaiseBodyFailure(E);
        raise;
      end;
    end;
    var NoBody := ResponseHasNoBody(FMethod, Result.StatusCode);
    var Delimited := Result.Headers.Contains('Content-Length') or
        Result.Headers.Contains('Transfer-Encoding');
    var Reusable := Result.KeepAlive and (NoBody or Delimited) and
        (Result.StatusCode <> THttpStatus.SwitchingProtocols) and
        (Pos('close', LowerCase(FUserHeaders.Value('Connection'))) = 0);
    Body := TClientBody.Create(Inner, Connection, FPool, Reusable);
  except
    Connection.Close;
    raise;
  end;
end;

// Follows a redirect when the client handles it: drops the body of Head and moves the request
// to the next target. False when Head is the response to return.
function TClientExchange.Follow(
  const Head: THttpResponseHead;
  const Body: TClientBody;
  var Redirects: Integer
): Boolean;
begin
  var Status := Head.StatusCode;
  var Location := Head.Headers.Value('Location');
  if not FClient.FHandleRedirects or not IsRedirect(Status) or (Location = '') then
    Exit(False);
  var DropBody := ((Status = THttpStatus.SeeOther) and (FMethod <> 'HEAD')) or
      (((Status = THttpStatus.MovedPermanently) or (Status = THttpStatus.Found)) and
      (FMethod = 'POST'));
  if not DropBody and not Rewind then
    Exit(False);
  var Next: TURI;
  try
    Next := FURI.Resolve(Location);
  except
    on E: EArgumentException do
      raise ENetHTTPClientException.Create('cannot follow the redirect: ' + E.Message);
  end;
  // From HTTPS to HTTP only when the client allows it (http.md 4.5).
  if (FURI.Scheme = 'https') and (Next.Scheme = 'http') and not FClient.FAllowInsecureRedirects then
    Exit(False);
  Body.Discard;
  if Redirects >= FClient.FMaxRedirects then
    raise ENetHTTPClientException.Create(
      'stopped after ' + IntToStr(FClient.FMaxRedirects) +
          ' redirects'
    );
  Next := ParseTarget(Next.ToString);
  if DropBody then
  begin
    if FMethod <> 'HEAD' then
      FMethod := 'GET';
    FSource := nil;
  end;
  FURI := Next;
  FCrossOrigin := OriginOf(Next) <> FOrigin;
  Inc(Redirects);
  Result := True;
end;

// Sends over the host's sender where it has one (TSenderExchange.Implementation.inc).
function SendOverSender(
  const Client: THTTPClient;
  const Method, URL: string;
  const Source, ResponseContent: TStream;
  const Headers: THttpHeaders;
  Streaming: Boolean
): IHTTPResponse; forward;

function THTTPClient.Send(
  const Method, URL: string;
  const Source, ResponseContent: TStream;
  const Headers: THttpHeaders;
  Streaming: Boolean
): IHTTPResponse;
begin
  if HasSender(URL) then
    Exit(SendOverSender(Self, Method, URL, Source, ResponseContent, Headers, Streaming));
  var Exchange := TClientExchange.Create(Self, Method, ParseTarget(URL), Source, Headers);
  var Redirects := 0;
  var Body: TClientBody;
  var Head := Exchange.RoundTrip(Body);
  while Exchange.Follow(Head, Body, Redirects) do
    Head := Exchange.RoundTrip(Body);
  var Response := THTTPResponse.Create(Head);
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

function THTTPClient.Get(const URL: string; const Headers: THttpHeaders): IHTTPResponse;
begin
  Result := Send('GET', URL, nil, nil, Headers, False);
end;

function THTTPClient.Get(
  const URL: string;
  const ResponseContent: TStream;
  const Headers: THttpHeaders
): IHTTPResponse;
begin
  Result := Send('GET', URL, nil, ResponseContent, Headers, False);
end;

function THTTPClient.Post(
  const URL: string;
  const Source: TStream;
  const Headers: THttpHeaders
): IHTTPResponse;
begin
  Result := Send('POST', URL, Source, nil, Headers, False);
end;

function THTTPClient.Post(const URL, Source: string; const Headers: THttpHeaders): IHTTPResponse;
begin
  Result := Send(
    'POST',
    URL,
    TBytesStream.Create(TEncoding.UTF8.GetBytes(Source)),
    nil,
    Headers,
    False
  );
end;

function THTTPClient.Put(
  const URL: string;
  const Source: TStream;
  const Headers: THttpHeaders
): IHTTPResponse;
begin
  Result := Send('PUT', URL, Source, nil, Headers, False);
end;

function THTTPClient.Put(const URL, Source: string; const Headers: THttpHeaders): IHTTPResponse;
begin
  Result := Send(
    'PUT',
    URL,
    TBytesStream.Create(TEncoding.UTF8.GetBytes(Source)),
    nil,
    Headers,
    False
  );
end;

function THTTPClient.Patch(
  const URL: string;
  const Source: TStream;
  const Headers: THttpHeaders
): IHTTPResponse;
begin
  Result := Send('PATCH', URL, Source, nil, Headers, False);
end;

function THTTPClient.Patch(const URL, Source: string; const Headers: THttpHeaders): IHTTPResponse;
begin
  Result := Send(
    'PATCH',
    URL,
    TBytesStream.Create(TEncoding.UTF8.GetBytes(Source)),
    nil,
    Headers,
    False
  );
end;

function THTTPClient.Delete(const URL: string; const Headers: THttpHeaders): IHTTPResponse;
begin
  Result := Send('DELETE', URL, nil, nil, Headers, False);
end;

function THTTPClient.Delete(
  const URL: string;
  const ResponseContent: TStream;
  const Headers: THttpHeaders
): IHTTPResponse;
begin
  Result := Send('DELETE', URL, nil, ResponseContent, Headers, False);
end;

function THTTPClient.Options(const URL: string; const Headers: THttpHeaders): IHTTPResponse;
begin
  Result := Send('OPTIONS', URL, nil, nil, Headers, False);
end;

function THTTPClient.Options(
  const URL: string;
  const ResponseContent: TStream;
  const Headers: THttpHeaders
): IHTTPResponse;
begin
  Result := Send('OPTIONS', URL, nil, ResponseContent, Headers, False);
end;

function THTTPClient.Head(const URL: string; const Headers: THttpHeaders): IHTTPResponse;
begin
  Result := Send('HEAD', URL, nil, nil, Headers, False);
end;

function THTTPClient.Execute(
  const Method, URL: string;
  const Source, ResponseContent: TStream;
  const Headers: THttpHeaders
): IHTTPResponse;
begin
  Result := Send(Method, URL, Source, ResponseContent, Headers, False);
end;

function THTTPClient.OpenStream(
  const Method, URL: string;
  const Source: TStream;
  const Headers: THttpHeaders
): IHTTPResponse;
begin
  Result := Send(Method, URL, Source, nil, Headers, True);
end;
