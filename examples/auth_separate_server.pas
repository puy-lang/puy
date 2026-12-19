program AuthSeparateServer;

// Logging in happens on an authentication server (an identity provider, IdP); the WebSocket
// servers only check what it issued. Three servers run here over the loopback interface: the
// IdP and two instances of one WebSocket service behind a load balancer. The IdP hands out
// three kinds of credentials, and the service checks each without asking the IdP for its keys:
//
// 1. Puy tickets signed with Ed25519. The IdP keeps the private key; the WebSocket servers have
//    only the public key (TAuthTicketSigners.Ed25519 with a TVerifyingKey), so a leak on their
//    side cannot forge tickets. The two instances share the replay table: otherwise a ticket
//    used on one could be used again on the other (routing a user to the same instance does not
//    help, because an attacker picks where to connect).
// 2. JWT access tokens, checked by TJwtVerifier with the IdP's public key (alg EdDSA).
// 3. Opaque access tokens, which only the IdP can read: Authorize asks the IdP's introspection
//    endpoint (RFC 7662) with THTTPClient.
//
// The client sends each of them the same way, in TWebSocketClientOptions.Ticket. Each identity
// is an opaque user ID ('u-1001'), not an e-mail address: tickets and tokens are not encrypted.

uses
  Puy.Crypto,
  Puy.Jwt,
  Puy.Net.AuthTickets,
  Puy.Net.HttpClient,
  Puy.Net.HttpServer,
  Puy.Net.Sockets,
  Puy.Net.WebSocket,
  Puy.Tasks,
  System.Generics.Collections,
  System.JSON,
  System.NetEncoding,
  System.SysUtils;

const
  Issuer = 'https://idp.example';
  Audience = 'jobs-api';
  // How the WebSocket servers authenticate themselves to the introspection endpoint
  IntrospectionClient = 'jobs-api:client-secret';

type
  // The IdP: it logs users in (here, a fixed password) and issues the credentials.
  TIdentityProvider = class(TRefObject)
  private
    FTickets: TAuthTickets;
    FJwtKey: TSigningKey;
    // Opaque access token -> user ID
    FOpaque: TDictionary<string, string>;
    function JwtFor(const User: string): string;
    function Introspect(const Request: THttpServerRequest): THttpServerResponse;
  public
    constructor Create(const TicketKey, JwtKey: TSigningKey);
    destructor Destroy; override;
    function Handle(const Request: THttpServerRequest): THttpServerResponse;
  end;

  // The replay table the WebSocket instances share. A stand-in for Redis
  // ("SET <nonce> 1 NX PXAT <ExpiresAt>"); here the instances run in one isolate, whose tasks
  // take turns, so a dictionary is enough.
  TSharedReplayStore = class(TRefObject, IAuthTicketReplayStore)
  private
    FUsed: TDictionary<string, Int64>;
  public
    constructor Create;
    destructor Destroy; override;
    function TryUse(const Nonce: string; ExpiresAt: Int64): Boolean;
  end;

  // One instance of the WebSocket service.
  TJobsServer = class(TRefObject)
  private
    FName: string;
    FTickets: TAuthTickets;
    FJwt: TJwtVerifier;
    FIdpUrl: string;
    function Introspection: THttpRequestAuthorizer;
  public
    constructor Create(
      const Name, IdpUrl: string;
      const TicketKey, JwtKey: TVerifyingKey;
      const Store: IAuthTicketReplayStore
    );
    function Handle(const Request: THttpServerRequest): THttpServerResponse;
  end;

function Base64Url(const S: string): string;
begin
  Result := TNetEncoding.Base64URL.EncodeBytesToString(TEncoding.UTF8.GetBytes(S));
end;

constructor TIdentityProvider.Create(const TicketKey, JwtKey: TSigningKey);
begin
  inherited Create;
  // Issues Puy tickets for the audience '/jobs' with the private key named 'auth-1'
  FTickets := TAuthTickets.Create([TAuthTicketSigners.Ed25519('auth-1', TicketKey)]);
  FJwtKey := JwtKey;
  FOpaque := TDictionary<string, string>.Create;
end;

destructor TIdentityProvider.Destroy;
begin
  FOpaque.Free;
  inherited;
end;

function TIdentityProvider.JwtFor(const User: string): string;
begin
  // Puy checks JWTs but does not issue them; an IdP in another language would. This one signs
  // by hand: base64url(header) "." base64url(payload) "." base64url(signature).
  var Now := TInstant.Now.ToUnixSeconds;
  var Input := Base64Url('{"alg":"EdDSA","kid":"jwt-1","typ":"JWT"}') + '.' +
      Base64Url(
        Format(
          '{"iss":"%s","aud":"%s","sub":"%s","iat":%d,"exp":%d}',
          [Issuer, Audience, User, Now, Now + 300]
        )
      );
  Result := Input + '.' +
      TNetEncoding.Base64URL.EncodeBytesToString(
        FJwtKey.Sign(TEncoding.ASCII.GetBytes(Input))
      );
end;

function TIdentityProvider.Introspect(const Request: THttpServerRequest): THttpServerResponse;
begin
  var Expected := 'Basic ' + TNetEncoding.Base64.Encode(IntrospectionClient);
  if Request.Headers.Value('Authorization') <> Expected then
    Exit(THttpServerResponse.Text('unauthorized', 401));
  // The body is a form with the field "token" (and maybe others, such as token_type_hint)
  var Token := '';
  for var Field in Request.ContentAsString.Split(['&']) do
    if Field.StartsWith('token=') then
      Token := TURLEncoding(TNetEncoding.URL).DecodeForm(Field.Substring(6));
  var User := '';
  var Answer := TJSONObject.Create;
  if (Token <> '') and FOpaque.TryGetValue(Token, User) then
  begin
    Answer.AddPair('active', TJSONBool.Create(True));
    Answer.AddPair('sub', User);
  end
  else
    // An unknown, expired or revoked token: RFC 7662 answers only "active": false
    Answer.AddPair('active', TJSONBool.Create(False));
  Result := THttpServerResponse.Text(Answer.ToJSON).WithHeader('Content-Type', 'application/json');
end;

function TIdentityProvider.Handle(const Request: THttpServerRequest): THttpServerResponse;
begin
  if Request.Path = '/introspect' then
    Exit(Introspect(Request));
  // The login: "<user ID>:<password>" in the body
  var Parts := Request.ContentAsString.Split([':']);
  if (Length(Parts) <> 2) or (Parts[1] <> 'secret') then
    Exit(THttpServerResponse.Text('wrong user or password', 401));
  var User := Parts[0];
  if Request.Path = '/ticket' then
    Exit(THttpServerResponse.Text(FTickets.Issue(User, '/jobs')));
  if Request.Path = '/jwt' then
    Exit(THttpServerResponse.Text(JwtFor(User)));
  if Request.Path = '/opaque' then
  begin
    var Token := TCryptoRandom.Token;
    FOpaque.Add(Token, User);
    Exit(THttpServerResponse.Text(Token));
  end;
  Result := THttpServerResponse.Text('not found', 404);
end;

constructor TSharedReplayStore.Create;
begin
  inherited Create;
  FUsed := TDictionary<string, Int64>.Create;
end;

destructor TSharedReplayStore.Destroy;
begin
  FUsed.Free;
  inherited;
end;

function TSharedReplayStore.TryUse(const Nonce: string; ExpiresAt: Int64): Boolean;
begin
  var Expiry: Int64 := 0;
  if FUsed.TryGetValue(Nonce, Expiry) and (Expiry >= TInstant.Now.ToUnixMillis) then
    Exit(False);
  // A real store would also let the entries go when they expire (Redis does with PXAT)
  FUsed.AddOrSetValue(Nonce, ExpiresAt);
  Result := True;
end;

constructor TJobsServer.Create(
  const Name, IdpUrl: string;
  const TicketKey, JwtKey: TVerifyingKey;
  const Store: IAuthTicketReplayStore
);
begin
  inherited Create;
  FName := Name;
  FIdpUrl := IdpUrl;
  // Only the public key: this server checks tickets and cannot issue them
  FTickets := TAuthTickets.Create(
    [TAuthTicketSigners.Ed25519('auth-1', TicketKey)],
    TAuthTicketOptions.Default,
    Store
  );
  var Options := TJwtVerifyOptions.Default;
  Options.Issuer := Issuer;
  Options.Audience := Audience;
  FJwt := TJwtVerifier.Create(Options);
  FJwt.AddKey('jwt-1', JwtKey);
end;

function TJobsServer.Introspection: THttpRequestAuthorizer;
begin
  var IdpUrl := FIdpUrl;
  Result :=
      function(const Request: THttpServerRequest; var Identity: string): Boolean
      begin
        Result := False;
        // The token comes in the subprotocol like a ticket, or as "Authorization: Bearer"
        var Token := '';
        if not TAuthTickets.ReadToken(Request, False, Token) then
          Exit;
        if Token = '' then
          Token := Request.BearerToken;
        if Token = '' then
          Exit;
        // Authorize may wait: the upgrade waits with it
        var Http := THTTPClient.Create;
        Http.ProxySettings := TProxySettings.None;
        Http.CustomHeaders['Authorization'] :=
            'Basic ' + TNetEncoding.Base64.Encode(IntrospectionClient);
        Http.ContentType := 'application/x-www-form-urlencoded';
        // Encode the token: a client-supplied value may contain '+', '&' or '%'
        var Response := Http.Post(
          IdpUrl + '/introspect',
          'token=' + TURLEncoding(TNetEncoding.URL).EncodeForm(Token)
        );
        if Response.StatusCode <> 200 then
          Exit;
        // Refuse an answer that is not a JSON object (ParseJSONValue gives nil on a failure)
        var Parsed := TJSONObject.ParseJSONValue(Response.ContentAsString);
        if not (Parsed is TJSONObject) then
          Exit;
        var Answer := TJSONObject(Parsed);
        var Active := False;
        if Answer.TryGetValue<Boolean>('active', Active) and Active then
          Result := Answer.TryGetValue<string>('sub', Identity);
      end;
end;

function TJobsServer.Handle(const Request: THttpServerRequest): THttpServerResponse;
begin
  var Options := TWebSocketAcceptOptions.Default;
  if Request.Path = '/jobs' then
    Options.Authorize := FTickets.Authorizer('/jobs')
  else if Request.Path = '/jobs-jwt' then
    Options.Authorize := FJwt.Authorizer()
  else if Request.Path = '/jobs-opaque' then
    Options.Authorize := Introspection()
  else
    Exit(THttpServerResponse.Text('not found', 404));
  var Name := FName;
  Result := TWebSocket.Accept(
    Request,
    Options,
    procedure(Ws: TWebSocket)
    begin
      Ws.SendText(Name + ' serves ' + Ws.Identity);
    end
  );
end;

type
  TRunning = record
    Server: THttpServer;
    Task: ITask;
    Url: string;
  end;

function Start(const Handler: THttpHandler): TRunning;
begin
  var Server := THttpServer.Create(Handler);
  Server.Listen(TIPEndPoint.Create(TIPAddress.Loopback, 0));
  Result := Default(TRunning);
  Result.Server := Server;
  Result.Url := Server.LocalEndPoints[0].ToString;
  Result.Task := TTask.Future(
    procedure
    begin
      Server.Run;
    end
  );
end;

procedure Stop(const Running: TRunning);
begin
  Running.Server.Shutdown;
  Running.Task.Wait;
end;

var
  Idp: TRunning;

function Credential(const Kind: string): string;
begin
  var Http := THTTPClient.Create;
  Http.ProxySettings := TProxySettings.None;
  Result := Http.Post('http://' + Idp.Url + '/' + Kind, 'u-1001:secret').ContentAsString;
end;

procedure Connect(const What, Url, Ticket: string);
begin
  var Options := TWebSocketClientOptions.Default;
  Options.Proxy := TProxySettings.None;
  Options.Ticket := Ticket;
  try
    var Ws := TWebSocket.Connect(Url, Options);
    WriteLn(What, ': ', Ws.Receive.Text);
    Ws.Close;
  except
    on E: EWebSocketHandshakeError do
      WriteLn(What, ': refused with ', E.StatusCode);
  end;
end;

begin
  // The IdP makes its keys; the WebSocket servers get the public halves from the configuration
  var TicketKey := TSigningKey.Generate(TSignatureAlgorithm.saEd25519);
  var JwtKey := TSigningKey.Generate(TSignatureAlgorithm.saEd25519);
  var Provider := TIdentityProvider.Create(TicketKey, JwtKey);
  Idp := Start(Provider.Handle);
  var IdpUrl := 'http://' + Idp.Url;

  var Shared: IAuthTicketReplayStore := TSharedReplayStore.Create;
  var JobsA := TJobsServer.Create(
    'instance A',
    IdpUrl,
    TicketKey.PublicKey,
    JwtKey.PublicKey,
    Shared
  );
  var A := Start(JobsA.Handle);
  var JobsB := TJobsServer.Create(
    'instance B',
    IdpUrl,
    TicketKey.PublicKey,
    JwtKey.PublicKey,
    Shared
  );
  var B := Start(JobsB.Handle);
  // A third instance that forgot to share the table: it lets a used ticket in again
  var JobsC := TJobsServer.Create(
    'instance C (own table)',
    IdpUrl,
    TicketKey.PublicKey,
    JwtKey.PublicKey,
    nil
  );
  var Lonely := Start(JobsC.Handle);

  WriteLn('-- 1. an Ed25519 ticket from the IdP');
  var Ticket := Credential('ticket');
  Connect('instance A', 'ws://' + A.Url + '/jobs', Ticket);
  Connect('the same ticket on instance B', 'ws://' + B.Url + '/jobs', Ticket);
  Connect('the same ticket on instance C', 'ws://' + Lonely.Url + '/jobs', Ticket);

  WriteLn('-- 2. a JWT access token from the IdP');
  var Jwt := Credential('jwt');
  Connect('instance A', 'ws://' + A.Url + '/jobs-jwt', Jwt);
  // An access token is not single-use: it opens connections until it expires
  Connect('instance B', 'ws://' + B.Url + '/jobs-jwt', Jwt);
  Connect('a ticket where a JWT is expected', 'ws://' + A.Url + '/jobs-jwt', Credential('ticket'));

  WriteLn('-- 3. an opaque access token, checked by introspection');
  Connect('instance B', 'ws://' + B.Url + '/jobs-opaque', Credential('opaque'));
  Connect('a token the IdP never issued', 'ws://' + B.Url + '/jobs-opaque', 'made-up-token');

  Stop(Lonely);
  Stop(B);
  Stop(A);
  Stop(Idp);
  WriteLn('servers stopped');
end.
