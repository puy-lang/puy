program AuthEventStream;

// Server-sent events for a signed-in user, with the ticket in the query.
// A browser's EventSource can send neither headers nor subprotocols, only the URL. The page
// keeps its access token in memory and sends it as "Authorization: Bearer" to the ticket
// endpoint (POST /events-ticket), then opens the stream at /events?ticket=<ticket>. The server
// checks the ticket with TAuthTickets.VerifyRequest, which reads the query ticket unless
// TAuthTicketOptions.AllowQueryTicket is False.
//
// A URL ends up in access logs. That is why the ticket is short-lived (30 seconds by default)
// and single-use; the long-lived access token itself never goes into the URL.

uses
  Puy.Crypto,
  Puy.Net.AuthTickets,
  Puy.Net.EventStream,
  Puy.Net.HttpClient,
  Puy.Net.HttpServer,
  Puy.Net.Sockets,
  Puy.Tasks,
  System.Generics.Collections,
  System.SysUtils;

type
  TFeedServer = class(TRefObject)
  private
    FTickets: TAuthTickets;
    // Access token -> opaque user ID
    FTokens: TDictionary<string, string>;
  public
    constructor Create;
    destructor Destroy; override;
    function Handle(const Request: THttpServerRequest): THttpServerResponse;
  end;

constructor TFeedServer.Create;
begin
  inherited Create;
  FTickets := TAuthTickets.Create(TCryptoRandom.Bytes(32));
  FTokens := TDictionary<string, string>.Create;
  FTokens.Add('token-of-alice', 'u-1001');
end;

destructor TFeedServer.Destroy;
begin
  FTokens.Free;
  inherited;
end;

function TFeedServer.Handle(const Request: THttpServerRequest): THttpServerResponse;
begin
  if (Request.Path = '/events-ticket') and (Request.Method = 'POST') then
  begin
    var User := '';
    if not FTokens.TryGetValue(Request.BearerToken, User) then
      Exit(THttpServerResponse.Text('unauthorized', 401));
    Exit(THttpServerResponse.Text(FTickets.Issue(User, '/events')));
  end;
  if Request.Path = '/events' then
  begin
    var User := '';
    if not FTickets.VerifyRequest(Request, '/events', User) then
      Exit(THttpServerResponse.Text('unauthorized', 401));
    // The ticket was only for opening the stream: it is used up, and the stream goes on
    Exit(
      THttpServerResponse.EventStream(
        procedure(Writer: TEventStreamWriter)
        begin
          Writer.Send('hello ' + User, 'welcome');
          for var I := 1 to 3 do
            Writer.Send('notification ' + IntToStr(I), 'notice', IntToStr(I));
        end
      )
    );
  end;
  Result := THttpServerResponse.Text('not found', 404);
end;

var
  Base: string;

function NewTicket(const AccessToken: string): string;
begin
  var Http := THTTPClient.Create;
  Http.ProxySettings := TProxySettings.None;
  Http.CustomHeaders['Authorization'] := 'Bearer ' + AccessToken;
  var Response := Http.Post(Base + '/events-ticket', '');
  WriteLn('ticket for ', AccessToken, ': ', Response.StatusCode);
  if Response.StatusCode = 200 then
    Result := Response.ContentAsString
  else
    Result := '';
end;

procedure Listen(const What, Url: string);
begin
  var Http := THTTPClient.Create;
  Http.ProxySettings := TProxySettings.None;
  var Response := Http.OpenStream('GET', Url);
  WriteLn(What, ': ', Response.StatusCode);
  if Response.StatusCode <> 200 then
    Exit;
  var Reader := TEventStreamReader.Create(Response.ContentStream);
  for var E in Reader do
    WriteLn('  ', E.Event, ' [', E.Id, '] ', E.Data);
end;

begin
  var Feed := TFeedServer.Create;
  var Server := THttpServer.Create(Feed.Handle);
  Server.Listen(TIPEndPoint.Create(TIPAddress.Loopback, 0));
  Base := 'http://' + Server.LocalEndPoints[0].ToString;
  var Running := TTask.Future(
    procedure
    begin
      Server.Run;
    end
  );

  var Ticket := NewTicket('token-of-alice');
  Listen('stream with the ticket', Base + '/events?ticket=' + Ticket);
  // Single use: a copy of the URL from a log no longer opens the stream
  Listen('the same URL again', Base + '/events?ticket=' + Ticket);
  Listen('no ticket', Base + '/events');
  NewTicket('token-of-nobody');

  Server.Shutdown;
  Running.Wait;
  WriteLn('server stopped');
end.
