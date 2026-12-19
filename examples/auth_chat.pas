program AuthChat;

// A chat room that lets in only the users who logged in, over the loopback interface.
// The browser-like client logs in with a password and gets a session cookie; it then asks the
// ticket endpoint (POST /ws-ticket, authenticated by the cookie) for a short-lived, single-use
// ticket and opens the WebSocket with it (TWebSocketClientOptions.Ticket, sent in the
// subprotocol). The server checks the ticket before the upgrade (TAuthTickets.Authorizer in
// TWebSocketAcceptOptions.Authorize) and reads who it is from Ws.Identity.
//
// The identity in a ticket is not encrypted, so the server puts an opaque user ID in it
// ('u-1001'), never an e-mail address or a name, and looks the display name up itself.

uses
  Puy.Crypto,
  Puy.Net.AuthTickets,
  Puy.Net.HttpClient,
  Puy.Net.HttpServer,
  Puy.Net.Sockets,
  Puy.Net.WebSocket,
  Puy.Tasks,
  System.Generics.Collections,
  System.SysUtils;

type
  TChatServer = class(TRefObject)
  private
    // In a real service the key comes from the configuration, at least 32 bytes
    FTickets: TAuthTickets;
    // Session ID (the cookie) -> user ID
    FSessions: TDictionary<string, string>;
    // User ID -> display name; the ticket carries only the ID
    FNames: TDictionary<string, string>;
    // The sockets in the room. The handlers run in tasks of the same isolate, which take turns,
    // so the list needs no lock.
    FRoom: TList<TWebSocket>;
    procedure Broadcast(const Text: string);
    procedure Chat(Ws: TWebSocket);
    function Login(const Request: THttpServerRequest): THttpServerResponse;
    function SessionUser(const Request: THttpServerRequest): string;
  public
    constructor Create;
    destructor Destroy; override;
    function Handle(const Request: THttpServerRequest): THttpServerResponse;
  end;

constructor TChatServer.Create;
begin
  inherited Create;
  FTickets := TAuthTickets.Create(TCryptoRandom.Bytes(32));
  FSessions := TDictionary<string, string>.Create;
  FNames := TDictionary<string, string>.Create;
  FNames.Add('u-1001', 'alice');
  FNames.Add('u-1002', 'bob');
  FRoom := TList<TWebSocket>.Create;
end;

destructor TChatServer.Destroy;
begin
  FRoom.Free;
  FNames.Free;
  FSessions.Free;
  inherited;
end;

procedure TChatServer.Broadcast(const Text: string);
begin
  for var Ws in FRoom.ToArray do
    try
      Ws.SendText(Text);
    except
      // A member whose peer is leaving stays in the list until its own handler ends;
      // skip it instead of failing the handler that broadcasts
      on E: EWebSocketError do
      begin
      end;
    end;
end;

procedure TChatServer.Chat(Ws: TWebSocket);
begin
  // Authorize already let the ticket in: Identity is the user ID it carried
  var Name := FNames[Ws.Identity];
  FRoom.Add(Ws);
  try
    Broadcast(Name + ' joined');
    for var Msg in Ws do
      Broadcast(Name + ': ' + Msg.Text);
  finally
    FRoom.Remove(Ws);
  end;
  Broadcast(Name + ' left');
end;

function TChatServer.Login(const Request: THttpServerRequest): THttpServerResponse;
begin
  // A stand-in for a real password check: "<name>:<password>" in the body
  var Parts := Request.ContentAsString.Split([':']);
  if (Length(Parts) <> 2) or (Parts[1] <> 'secret') then
    Exit(THttpServerResponse.Text('wrong name or password', 401));
  for var Pair in FNames do
    if Pair.Value = Parts[0] then
    begin
      var Session := TCryptoRandom.Token;
      FSessions.Add(Session, Pair.Key);
      Exit(
        THttpServerResponse.Text('welcome, ' + Pair.Value).WithHeader(
          'Set-Cookie',
          'session=' + Session + '; Path=/; HttpOnly; SameSite=Strict'
        )
      );
    end;
  Result := THttpServerResponse.Text('wrong name or password', 401);
end;

function TChatServer.SessionUser(const Request: THttpServerRequest): string;
begin
  if not FSessions.TryGetValue(Request.Cookie('session'), Result) then
    Result := '';
end;

function TChatServer.Handle(const Request: THttpServerRequest): THttpServerResponse;
begin
  if (Request.Path = '/login') and (Request.Method = 'POST') then
    Exit(Login(Request));
  if (Request.Path = '/ws-ticket') and (Request.Method = 'POST') then
  begin
    // The ticket endpoint is an ordinary request: the session cookie authenticates it
    var User := SessionUser(Request);
    if User = '' then
      Exit(THttpServerResponse.Text('log in first', 401));
    Exit(THttpServerResponse.Text(FTickets.Issue(User, '/chat')));
  end;
  if Request.Path = '/chat' then
  begin
    var Options := TWebSocketAcceptOptions.Default;
    // Checked before the upgrade: a missing, forged, expired or used ticket gets 401 and the
    // procedure never runs. The audience '/chat' keeps a ticket issued for another endpoint out.
    Options.Authorize := FTickets.Authorizer('/chat');
    Exit(TWebSocket.Accept(Request, Options, Chat));
  end;
  Result := THttpServerResponse.Text('not found', 404);
end;

var
  Base: string;

function LogIn(const Credentials: string): THTTPClient;
begin
  Result := THTTPClient.Create;
  Result.ProxySettings := TProxySettings.None;
  var Response := Result.Post('http://' + Base + '/login', Credentials);
  WriteLn(
    'login ',
    Credentials.Split([':'])[0],
    ': ',
    Response.StatusCode,
    ' ',
    Response.ContentAsString
  );
end;

function TicketOptions(const Ticket: string): TWebSocketClientOptions;
begin
  Result := TWebSocketClientOptions.Default;
  Result.Proxy := TProxySettings.None;
  Result.Ticket := Ticket;
end;

function Join(const Http: THTTPClient): TWebSocket;
begin
  // The cookie jar of Http sends the session cookie with the request for a ticket
  var Ticket := Http.Post('http://' + Base + '/ws-ticket', '').ContentAsString;
  Result := TWebSocket.Connect('ws://' + Base + '/chat', TicketOptions(Ticket));
end;

procedure Hear(const Who: string; const Ws: TWebSocket);
begin
  WriteLn('  ', Who, ' hears: ', Ws.Receive.Text);
end;

procedure TryConnect(const What, Ticket: string);
begin
  try
    TWebSocket.Connect('ws://' + Base + '/chat', TicketOptions(Ticket)).Close;
    WriteLn(What, ': connected');
  except
    on E: EWebSocketHandshakeError do
      WriteLn(What, ': refused with ', E.StatusCode);
  end;
end;

begin
  var Chat := TChatServer.Create;
  var Server := THttpServer.Create(Chat.Handle);
  Server.Listen(TIPEndPoint.Create(TIPAddress.Loopback, 0));
  Base := Server.LocalEndPoints[0].ToString;
  var Running := TTask.Future(
    procedure
    begin
      Server.Run;
    end
  );

  var Alice := LogIn('alice:secret');
  var Bob := LogIn('bob:secret');
  LogIn('mallory:guess');

  WriteLn('alice joins');
  var AliceWs := Join(Alice);
  Hear('alice', AliceWs);
  WriteLn('bob joins');
  var BobWs := Join(Bob);
  Hear('alice', AliceWs);
  Hear('bob', BobWs);

  AliceWs.SendText('hi bob');
  Hear('alice', AliceWs);
  Hear('bob', BobWs);
  BobWs.SendText('hello alice');
  Hear('alice', AliceWs);
  Hear('bob', BobWs);

  BobWs.Close;
  Hear('alice', AliceWs);
  AliceWs.Close;

  // Without the session cookie there is no ticket
  var Stranger := THTTPClient.Create;
  Stranger.ProxySettings := TProxySettings.None;
  var NoTicket := Stranger.Post('http://' + Base + '/ws-ticket', '');
  WriteLn('ticket without a session: ', NoTicket.StatusCode, ' ', NoTicket.ContentAsString);
  TryConnect('no ticket', '');
  TryConnect('a made-up ticket', 'hs256.default.dS0xMDAx.4102444800.AAAAAAAAAAAAAAAAAAAAAA.AAAA');

  // A ticket is used once: whoever copies it from a log after alice is too late
  var Ticket := Alice.Post('http://' + Base + '/ws-ticket', '').ContentAsString;
  TryConnect('a fresh ticket', Ticket);
  TryConnect('the same ticket again', Ticket);

  Server.Shutdown;
  Running.Wait;
  WriteLn('server stopped');
end.
