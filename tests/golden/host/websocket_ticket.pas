// puy-test: test-net, clock=0, random=12345
program WebSocketTicket;

// TWebSocketClientOptions.Ticket over loopback TCP: the client sends the ticket in the
// subprotocol (puy.ticket.<ticket> and the mark puy.ticket, the default) or in the query, the
// server checks it with TAuthTickets.Authorizer and gives its identity, chooses the mark without
// writing the ticket back (Subprotocol stays empty on both ends) or the application's
// subprotocol, refuses two tickets with 400 (with or without Authorize, after the Origin), and a
// TWebSocketListener does the same.
uses
  System.SysUtils, Puy.IO, Puy.Net.Sockets, Puy.Net.Http, Puy.Net.HttpClient, Puy.Net.HttpServer,
  Puy.Net.Transport, Puy.Net.AuthTickets, Puy.Net.WebSocket, Puy.Crypto, Puy.Tasks;

type
  // The fixed source of random bytes gives every ticket the same nonce: a table that lets each
  // one in (the replay table is Puy.Net.AuthTickets's, tested there).
  TOpenStore = class(TRefObject, IAuthTicketReplayStore)
  public
    function TryUse(const Nonce: string; ExpiresAt: Int64): Boolean;
  end;

function TOpenStore.TryUse(const Nonce: string; ExpiresAt: Int64): Boolean;
begin
  Result := True;
end;

var
  Tickets: TAuthTickets;
  Base: string;
  Server: THttpServer;

// The subprotocols of Request, the issued tickets (which differ from run to run) hidden.
function Offered(const Request: THttpServerRequest): string;
begin
  Result := '';
  for var Name in Request.Headers.ListItems('Sec-WebSocket-Protocol') do
  begin
    if Result <> '' then
      Result := Result + ', ';
    if Name.StartsWith('puy.ticket.') and (Length(Name) > 40) then
      Result := Result + 'puy.ticket.<ticket>'
    else
      Result := Result + Name;
  end;
end;

// The target of Request, an issued ticket of the query hidden.
function TargetText(const Request: THttpServerRequest): string;
begin
  Result := Request.Path;
  if Request.Query <> '' then
  begin
    var Query := Request.Query;
    var Mark := Pos('ticket=', Query);
    if (Mark > 0) and (Length(Request.QueryParam('ticket')) > 40) then
      Query := Copy(Query, 1, Mark + 6) + '<ticket>';
    Result := Result + '?' + Query;
  end;
end;

function Handle(const Request: THttpServerRequest): THttpServerResponse;
begin
  if Request.Path = '/ws-ticket' then
    Exit(THttpServerResponse.Text(Tickets.Issue(Request.QueryParam('user'), '/chat')));
  WriteLn('  server: ', TargetText(Request), ' [', Offered(Request), ']');
  var Options := TWebSocketAcceptOptions.Default;
  if Request.Path = '/chat' then
  begin
    Options.Authorize := Tickets.Authorizer('/chat');
    if Request.QueryParam('app') = '1' then
      Options.Subprotocols := ['chat.v2', 'chat.v1'];
  end;
  Result := TWebSocket.Accept(Request, Options,
    procedure(Ws: TWebSocket)
    begin
      Ws.SendText('hello [' + Ws.Identity + '] subprotocol [' + Ws.Subprotocol + ']');
    end);
  if Result.Headers.Contains('Sec-WebSocket-Protocol') then
    WriteLn('  answer: Sec-WebSocket-Protocol: ', Result.Headers.Value('Sec-WebSocket-Protocol'));
end;

function NewTicket(const User: string): string;
begin
  var Http := THTTPClient.Create;
  Http.ProxySettings := TProxySettings.None;
  Result := Http.Get('http://' + Server.LocalEndPoints[0].ToString + '/ws-ticket?user=' + User).ContentAsString;
end;

function ClientOptions(const Ticket: string; Placement: TWebSocketTicketPlacement): TWebSocketClientOptions;
begin
  Result := TWebSocketClientOptions.Default;
  Result.Proxy := TProxySettings.None;
  Result.Ticket := Ticket;
  Result.TicketPlacement := Placement;
end;

procedure TryConnect(const Url: string; const Options: TWebSocketClientOptions);
begin
  try
    var Ws := TWebSocket.Connect(Url, Options);
    WriteLn('  client: ', Ws.Receive.Text, ', client subprotocol [', Ws.Subprotocol, '], answered [',
      Ws.ResponseHeaders.Value('Sec-WebSocket-Protocol'), ']');
    Ws.Close;
  except
    on E: EWebSocketHandshakeError do
      WriteLn('  client: ', E.ClassName, ' ', E.StatusCode, ': ', E.Message);
  end;
end;

// Sends a handshake by hand with the header lines Extra and prints the status and the body.
procedure Raw(const EndPoint: TIPEndPoint; const Path, Extra: string);
begin
  var Client := TTcpClient.Connect(EndPoint);
  try
    var Bytes := TEncoding.UTF8.GetBytes('GET ' + Path + ' HTTP/1.1'#13#10'Host: ' + EndPoint.ToString + #13#10 +
      'Upgrade: websocket'#13#10'Connection: Upgrade'#13#10'Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ=='#13#10 +
      'Sec-WebSocket-Version: 13'#13#10 + Extra + #13#10);
    Client.WriteBuffer(Bytes, Length(Bytes));
    var Reader := THttpReader.Create(Client, THttpLimits.ClientDefault);
    var Head := Reader.ReadResponseHead;
    var Body := Reader.OpenResponseBody(Head, 'GET');
    var Text := '';
    var Buffer: TBytes;
    SetLength(Buffer, 200);
    var N := Body.Read(Buffer, 0, Length(Buffer));
    while N > 0 do
    begin
      Text := Text + TEncoding.UTF8.GetString(Buffer, 0, N);
      N := Body.Read(Buffer, 0, Length(Buffer));
    end;
    WriteLn('  raw: ', Head.StatusCode, ' ', Text);
  finally
    Client.Close;
  end;
end;

const
  TwoTickets = 'Sec-WebSocket-Protocol: puy.ticket.a, puy.ticket.b, puy.ticket'#13#10;

begin
  Tickets := TAuthTickets.Create([TAuthTicketSigners.Hmac(THashAlgorithm.haSHA256, 'default',
    TEncoding.UTF8.GetBytes('0123456789abcdef0123456789abcdef'))], TAuthTicketOptions.Default,
    TOpenStore.Create);
  Server := THttpServer.Create(Handle);
  Server.Listen(TIPEndPoint.Parse('127.0.0.1:0'));
  Base := 'ws://' + Server.LocalEndPoints[0].ToString;
  var Running := TTask.Future(
    procedure
    begin
      Server.Run;
    end);

  WriteLn('-- in the subprotocol (the default)');
  TryConnect(Base + '/chat', ClientOptions(NewTicket('alice'), TWebSocketTicketPlacement.Subprotocol));
  WriteLn('-- in the subprotocol, with the application''s subprotocols');
  var Options := ClientOptions(NewTicket('bob'), TWebSocketTicketPlacement.Subprotocol);
  Options.Subprotocols := ['chat.v1', 'chat.v3'];
  TryConnect(Base + '/chat?app=1', Options);
  WriteLn('-- in the query');
  TryConnect(Base + '/chat?room=1', ClientOptions(NewTicket('carol'), TWebSocketTicketPlacement.Query));
  WriteLn('-- a ticket for another audience');
  TryConnect(Base + '/chat', ClientOptions(Tickets.Issue('dave', '/other'), TWebSocketTicketPlacement.Subprotocol));
  WriteLn('-- no ticket');
  TryConnect(Base + '/chat', ClientOptions('', TWebSocketTicketPlacement.Subprotocol));
  WriteLn('-- a ticket of another form, without Authorize');
  TryConnect(Base + '/open', ClientOptions('fixed-Ticket_1.2', TWebSocketTicketPlacement.Subprotocol));
  TryConnect(Base + '/open?a=1', ClientOptions('fixed-Ticket_1.2', TWebSocketTicketPlacement.Query));
  WriteLn('-- two tickets: 400, with or without Authorize, after the Origin');
  Raw(Server.LocalEndPoints[0], '/chat', TwoTickets);
  Raw(Server.LocalEndPoints[0], '/open', 'Sec-WebSocket-Protocol: puy.ticket.a'#13#10'Sec-WebSocket-Protocol: puy.ticket.b'#13#10);
  Raw(Server.LocalEndPoints[0], '/chat', TwoTickets + 'Origin: https://evil.test'#13#10);
  WriteLn('-- the mark alone is chosen, the ticket alone is not');
  Raw(Server.LocalEndPoints[0], '/open', 'Sec-WebSocket-Protocol: puy.ticket'#13#10);
  Raw(Server.LocalEndPoints[0], '/open', 'Sec-WebSocket-Protocol: puy.ticket.a'#13#10);
  Server.Shutdown;
  Running.Wait;

  WriteLn('-- TWebSocketListener over TCP');
  var AcceptOptions := TWebSocketAcceptOptions.Default;
  AcceptOptions.Authorize := Tickets.Authorizer('/chat');
  var Listener: IStreamListener := TWebSocketListener.Create(
    TTransport.Listen('tcp://127.0.0.1:0'), '/chat', AcceptOptions);
  var EndPoint := TIPEndPoint.Parse(Copy(Listener.Address, 6, Length(Listener.Address) - 10));
  var Accepting := TTask.Future<string>(
    function: string
    begin
      Result := '';
      for var I := 1 to 2 do
      begin
        var Stream := Listener.AcceptStream;
        try
          var Buffer: TBytes;
          SetLength(Buffer, 1);
          Stream.Read(Buffer, 0, 1);
          var Socket := TWebSocketStream(Stream).Socket;
          Result := Result + '[' + Socket.Identity + '] subprotocol [' + Socket.Subprotocol + '] ';
        except
          on E: EWebSocketHandshakeError do
            Result := Result + E.StatusCode.ToString + ' ' + E.Message + ' ';
        end;
        Stream.Close;
      end;
    end);
  var Ws := TWebSocket.Connect('ws://' + EndPoint.ToString + '/chat',
    ClientOptions(Tickets.Issue('erin', '/chat'), TWebSocketTicketPlacement.Subprotocol));
  WriteLn('  client subprotocol [', Ws.Subprotocol, '], answered [', Ws.ResponseHeaders.Value('Sec-WebSocket-Protocol'), ']');
  Ws.SendBinary([1]);
  Raw(EndPoint, '/chat', TwoTickets);
  WriteLn('  listener: ', Accepting.Value.Trim);
  Ws.Close;
  Listener.Close;

  WriteLn('-- the names of the ticket are reserved on the server');
  var Reserved: TArray<string> := ['puy.ticket', 'puy.ticket.x'];
  for var Name in Reserved do
  begin
    AcceptOptions := TWebSocketAcceptOptions.Default;
    AcceptOptions.Subprotocols := ['chat', Name];
    try
      TWebSocketListener.Create(TTransport.Listen('tcp://127.0.0.1:0'), '/chat', AcceptOptions);
    except
      on E: EArgumentException do
        WriteLn('  ', E.ClassName, ': ', E.Message);
    end;
  end;
end.
